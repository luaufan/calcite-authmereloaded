use std::collections::HashSet;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use crate::chunk::HeightmapKind;
use crate::feature::blocks::{HORIZONTAL, above, below, block, known, offset, relative, shuffle, with, with_flag};
use crate::feature::defs::{DecoratorDef, ProviderDef};
use crate::feature::java_set::PosSet;
use crate::feature::level::FeatureLevel;
use crate::feature::traits::can_be_replaced;
use crate::feature::tree::{KNOWN_SHAPE, shelf};

const HIVE_DIRECTIONS: [Direction; 3] = [Direction::East, Direction::South, Direction::West];
const HIVE_FACING: Direction = Direction::South;

pub struct Context<'c, L: FeatureLevel> {
    pub level: &'c mut L,
    pub random: &'c mut L::Random,
    pub logs: Vec<[i32; 3]>,
    pub leaves: Vec<[i32; 3]>,
    pub roots: Vec<[i32; 3]>,
    decorations: Option<&'c mut PosSet>,
}

fn by_height(set: &PosSet) -> Vec<[i32; 3]> {
    let mut positions = set.to_vec();
    positions.sort_by_key(|position| position[1]);
    positions
}

impl<'c, L: FeatureLevel> Context<'c, L> {
    pub fn new(
        level: &'c mut L,
        random: &'c mut L::Random,
        logs: &PosSet,
        leaves: &PosSet,
        roots: &PosSet,
        decorations: Option<&'c mut PosSet>,
    ) -> Context<'c, L> {
        Context {
            level,
            random,
            logs: by_height(logs),
            leaves: by_height(leaves),
            roots: by_height(roots),
            decorations,
        }
    }

    pub fn set_block(&mut self, position: [i32; 3], state: BlockState) {
        if let Some(decorations) = self.decorations.as_deref_mut() {
            decorations.insert(position);
        }
        self.level.set_block(self.random, position, state, KNOWN_SHAPE);
    }

    pub fn is_air(&self, position: [i32; 3]) -> bool {
        self.level.block(position).is_air()
    }

    pub fn is_water_or_water_nearby(&self, position: [i32; 3]) -> bool {
        let water = known().water;
        [
            position,
            offset(position, 1, 0, 0),
            offset(position, -1, 0, 0),
            offset(position, 0, 0, -1),
            offset(position, 0, 0, 1),
        ]
        .iter()
        .any(|&at| self.level.block(at).block() == water)
    }

    fn place_vine(&mut self, position: [i32; 3], side: &str) {
        self.set_block(position, with_flag(known().vine.default_state(), side, true));
    }

    fn provided(&mut self, provider: &ProviderDef, position: [i32; 3]) -> BlockState {
        provider.state(&mut *self.level, self.random, position)
    }

    fn lowest_trunk_or_root(&self) -> Vec<[i32; 3]> {
        if self.roots.is_empty() {
            self.logs.clone()
        } else if !self.logs.is_empty() && self.roots[0][1] == self.logs[0][1] {
            self.logs.iter().chain(&self.roots).copied().collect()
        } else {
            self.roots.clone()
        }
    }

    pub fn decorate(&mut self, decorator: &DecoratorDef) {
        match decorator {
            DecoratorDef::Beehive(chance) => self.beehive(*chance),
            DecoratorDef::Cocoa(chance) => self.cocoa(*chance),
            DecoratorDef::LeaveVine(chance) => {
                for leaf in self.leaves.clone() {
                    for (direction, side) in [
                        (Direction::West, "east"),
                        (Direction::East, "west"),
                        (Direction::North, "south"),
                        (Direction::South, "north"),
                    ] {
                        let position = direction.relative(leaf);
                        if self.random.next_float() < *chance && self.is_air(position) {
                            self.hanging_vine(position, side);
                        }
                    }
                }
            }
            DecoratorDef::TrunkVine => {
                for log in self.logs.clone() {
                    for (direction, side) in [
                        (Direction::West, "east"),
                        (Direction::East, "west"),
                        (Direction::North, "south"),
                        (Direction::South, "north"),
                    ] {
                        let position = direction.relative(log);
                        if self.random.next_int_bounded(3) > 0 && self.is_air(position) {
                            self.place_vine(position, side);
                        }
                    }
                }
            }
            DecoratorDef::AlterGround(provider) => self.alter_ground(provider),
            DecoratorDef::AttachedToLeaves {
                chance,
                exclusion_xz,
                exclusion_y,
                provider,
                required_empty,
                directions,
            } => {
                let mut excluded = HashSet::new();
                let mut leaves = self.leaves.clone();
                shuffle(&mut leaves, self.random);
                for leaf in leaves {
                    let direction = directions[self.random.next_int_bounded(directions.len() as i32) as usize];
                    let position = direction.relative(leaf);
                    if excluded.contains(&position)
                        || self.random.next_float() >= *chance
                        || !(1..=*required_empty).all(|distance| self.is_air(relative(leaf, direction, distance)))
                    {
                        continue;
                    }
                    for x in -exclusion_xz..=*exclusion_xz {
                        for y in -exclusion_y..=*exclusion_y {
                            for z in -exclusion_xz..=*exclusion_xz {
                                excluded.insert(offset(position, x, y, z));
                            }
                        }
                    }
                    let state = self.provided(provider, position);
                    self.set_block(position, state);
                }
            }
            DecoratorDef::AttachedToLogs { chance, provider, directions } => {
                let mut logs = self.logs.clone();
                shuffle(&mut logs, self.random);
                for log in logs {
                    let direction = directions[self.random.next_int_bounded(directions.len() as i32) as usize];
                    let position = direction.relative(log);
                    if self.random.next_float() <= *chance && self.is_air(position) {
                        let state = self.provided(provider, position);
                        self.set_block(position, state);
                    }
                }
            }
            DecoratorDef::PlaceOnGround { tries, radius, height, provider } => {
                self.place_on_ground(*tries, *radius, *height, provider)
            }
            DecoratorDef::PaleMoss { leaves, trunk, ground, patch } => self.pale_moss(*leaves, *trunk, *ground, *patch),
            DecoratorDef::CreakingHeart(chance) => self.creaking_heart(*chance),
            DecoratorDef::ShelfMushroom(chance) => shelf::place(self, *chance),
        }
    }

    fn hanging_vine(&mut self, position: [i32; 3], side: &str) {
        self.place_vine(position, side);
        let mut position = below(position);
        let mut remaining = 4;
        while self.is_air(position) && remaining > 0 {
            self.place_vine(position, side);
            position = below(position);
            remaining -= 1;
        }
    }

    fn beehive(&mut self, chance: f32) {
        if self.logs.is_empty() || self.random.next_float() >= chance {
            return;
        }
        let first_log = self.logs[0][1];
        let hive_y = match self.leaves.first() {
            Some(leaf) => (leaf[1] - 1).max(first_log + 1),
            None => (first_log + 1 + self.random.next_int_bounded(3)).min(self.logs[self.logs.len() - 1][1]),
        };
        let mut placements: Vec<[i32; 3]> = self
            .logs
            .iter()
            .filter(|log| log[1] == hive_y)
            .flat_map(|&log| HIVE_DIRECTIONS.map(|direction| direction.relative(log)))
            .collect();
        if placements.is_empty() {
            return;
        }
        shuffle(&mut placements, self.random);
        let Some(&hive) = placements.iter().find(|&&at| self.is_air(at) && self.is_air(HIVE_FACING.relative(at)))
        else {
            return;
        };
        let nest = block("minecraft:bee_nest").default_state();
        self.set_block(hive, with(nest, "facing", HIVE_FACING.name()));
        if self.level.is_beehive(hive) {
            let count = 2 + self.random.next_int_bounded(2);
            for _ in 0..count {
                let ticks_in_hive = self.random.next_int_bounded(599);
                self.level.store_bee(hive, ticks_in_hive);
            }
        }
    }

    fn cocoa(&mut self, chance: f32) {
        if self.random.next_float() >= chance || self.logs.is_empty() {
            return;
        }
        let tree_y = self.logs[0][1];
        let cocoa = block("minecraft:cocoa").default_state();
        for log in self.logs.clone().into_iter().filter(|log| log[1] - tree_y <= 2) {
            for direction in HORIZONTAL {
                if self.random.next_float() <= 0.25 {
                    let position = direction.opposite().relative(log);
                    if self.is_air(position) {
                        let age = self.random.next_int_bounded(3).to_string();
                        self.set_block(position, with(with(cocoa, "age", &age), "facing", direction.name()));
                    }
                }
            }
        }
    }

    fn alter_ground(&mut self, provider: &ProviderDef) {
        let positions = self.lowest_trunk_or_root();
        let Some(first) = positions.first() else {
            return;
        };
        let min_y = first[1];
        for position in positions.iter().copied().filter(|position| position[1] == min_y) {
            self.ground_circle(provider, offset(position, -1, 0, -1));
            self.ground_circle(provider, offset(position, 2, 0, -1));
            self.ground_circle(provider, offset(position, -1, 0, 2));
            self.ground_circle(provider, offset(position, 2, 0, 2));
            for _ in 0..5 {
                let placement = self.random.next_int_bounded(64);
                let (x, z) = (placement % 8, placement / 8);
                if x == 0 || x == 7 || z == 0 || z == 7 {
                    self.ground_circle(provider, offset(position, -3 + x, 0, -3 + z));
                }
            }
        }
    }

    fn ground_circle(&mut self, provider: &ProviderDef, center: [i32; 3]) {
        for x in -2..=2 {
            for z in -2..=2 {
                if x * x + z * z == 8 {
                    continue;
                }
                let column = offset(center, x, 0, z);
                for dy in (-3..=2).rev() {
                    let cursor = offset(column, 0, dy, 0);
                    if let Some(state) = provider.optional_state(&mut *self.level, self.random, cursor) {
                        self.set_block(cursor, state);
                        break;
                    }
                    if !self.is_air(cursor) && dy < 0 {
                        break;
                    }
                }
            }
        }
    }

    fn place_on_ground(&mut self, tries: i32, radius: i32, height: i32, provider: &ProviderDef) {
        let positions = self.lowest_trunk_or_root();
        let Some(&origin) = positions.first() else {
            return;
        };
        let (mut min, mut max) = (origin, origin);
        for position in positions.iter().filter(|position| position[1] == origin[1]) {
            min = [min[0].min(position[0]), origin[1], min[2].min(position[2])];
            max = [max[0].max(position[0]), origin[1], max[2].max(position[2])];
        }
        let min = offset(min, -radius, -height, -radius);
        let max = offset(max, radius, height, radius);
        let between = |random: &mut L::Random, low: i32, high: i32| random.next_int_bounded(high - low + 1) + low;
        for _ in 0..tries {
            let x = between(self.random, min[0], max[0]);
            let y = between(self.random, min[1], max[1]);
            let z = between(self.random, min[2], max[2]);
            let ground = [x, y, z];
            let up = above(ground);
            let over = self.level.block(up);
            if (over.is_air() || over.block() == known().vine)
                && self.level.block(ground).is_solid_render()
                && self.level.height(HeightmapKind::MotionBlockingNoLeaves, x, z) <= up[1]
            {
                let state = self.provided(provider, up);
                self.set_block(up, state);
            }
        }
    }

    fn pale_moss(&mut self, leaves: f32, trunk: f32, ground: f32, patch: u16) {
        let mut logs = self.logs.clone();
        shuffle(&mut logs, self.random);
        let Some(lowest) = logs.iter().copied().reduce(|best, log| if log[1] < best[1] { log } else { best }) else {
            return;
        };
        if self.random.next_float() < ground {
            self.level.place_feature(self.random, patch, above(lowest));
        }
        for (positions, chance) in [(self.logs.clone(), trunk), (self.leaves.clone(), leaves)] {
            for position in positions {
                if self.random.next_float() < chance && self.is_air(below(position)) {
                    self.moss_hanger(below(position));
                }
            }
        }
    }

    fn moss_hanger(&mut self, mut position: [i32; 3]) {
        let moss = block("minecraft:pale_hanging_moss").default_state();
        while self.is_air(below(position)) && self.random.next_float() >= 0.5 {
            self.set_block(position, with_flag(moss, "tip", false));
            position = below(position);
        }
        self.set_block(position, with_flag(moss, "tip", true));
    }

    fn creaking_heart(&mut self, chance: f32) {
        if self.logs.is_empty() || self.random.next_float() >= chance {
            return;
        }
        let mut placements = self.logs.clone();
        shuffle(&mut placements, self.random);
        let logs = known().logs;
        let Some(&heart) = placements.iter().find(|&&at| {
            Direction::ALL.iter().all(|direction| logs.contains(self.level.block(direction.relative(at)).block()))
        }) else {
            return;
        };
        let state = with(block("minecraft:creaking_heart").default_state(), "creaking_heart_state", "dormant");
        self.set_block(heart, with_flag(state, "natural", true));
    }

    pub fn is_replaceable(&self, position: [i32; 3]) -> bool {
        can_be_replaced(self.level.block(position))
    }
}
