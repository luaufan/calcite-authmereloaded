use std::collections::HashSet;

use calcite_data::{BlockState, Direction};

use crate::feature::traits::{Fluid, fluid};
use crate::template::classes::{LiquidContainer, liquid_container};
use crate::template::level::TemplateLevel;

const FILL_DIRECTIONS: [Direction; 5] = [Direction::Up, Direction::North, Direction::East, Direction::South, Direction::West];

pub struct Fluids {
    apply: bool,
    to_fill: Vec<[i32; 3]>,
    locked: HashSet<[i32; 3]>,
}

impl Fluids {
    pub fn new(apply: bool) -> Fluids {
        Fluids { apply, to_fill: Vec::new(), locked: HashSet::new() }
    }

    pub fn before<L: TemplateLevel>(&self, level: &mut L, pos: [i32; 3]) -> Option<Fluid> {
        self.apply.then(|| level.loading_fluid(pos))
    }

    pub fn after<L: TemplateLevel>(&mut self, level: &mut L, random: &mut L::Random, pos: [i32; 3], state: BlockState, previous: Option<Fluid>) {
        let Some(previous) = previous else {
            return;
        };
        if fluid(state).is_source() {
            self.locked.insert(pos);
        } else if liquid_container(state.block()) != LiquidContainer::None {
            level.place_liquid(random, pos, state, previous);
            if !previous.is_source() {
                self.to_fill.push(pos);
            }
        }
    }

    pub fn fill<L: TemplateLevel>(&mut self, level: &mut L, random: &mut L::Random) {
        let locked = &self.locked;
        let mut filled = true;
        while filled && !self.to_fill.is_empty() {
            filled = false;
            self.to_fill.retain(|&pos| {
                let mut to_place = level.loading_fluid(pos);
                for direction in FILL_DIRECTIONS {
                    if to_place.is_source() {
                        break;
                    }
                    let neighbor_pos = direction.relative(pos);
                    let neighbor = level.loading_fluid(neighbor_pos);
                    if neighbor.is_source() && !locked.contains(&neighbor_pos) {
                        to_place = neighbor;
                    }
                }
                if !to_place.is_source() {
                    return true;
                }
                let state = level.loading_block(pos);
                if liquid_container(state.block()) == LiquidContainer::None {
                    return true;
                }
                level.place_liquid(random, pos, state, to_place);
                filled = true;
                false
            });
        }
    }
}
