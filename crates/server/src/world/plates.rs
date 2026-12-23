use calcite_data::{Block, BlockState, PlateKind, RedstoneRule};
use calcite_loot::SlotItems;
use calcite_physics::{Aabb, CollisionContext, outline_shape};

use super::Level;
use super::blocks::{Pos, UPDATE_CLIENTS};
use super::entity_reach::reaches;
use super::game_events::{Context, Source};
use super::interaction::with;
use super::redstone::plate_signal;

const POWERED: &str = "powered";
const POWER: &str = "power";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const BLOCK_DEACTIVATE: &str = "minecraft:block_deactivate";
const TOUCH_MIN: f64 = 1.0 / 16.0;
const TOUCH_MAX: f64 = 15.0 / 16.0;
const TOUCH_TOP: f64 = 4.0 / 16.0;
const MAX_SIGNAL: f32 = 15.0;
const CLICK_VOLUME: f32 = 1.0;
const CLICK_PITCH: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct Occupant {
    pub area: Aabb,
    pub position: [f64; 3],
    pub living: bool,
    pub parts: usize,
    pub part: bool,
    pub arrow: Option<Source>,
    pub cart: Option<CartOccupant>,
}

impl Occupant {
    fn is_in(&self, area: &Aabb) -> bool {
        self.area.intersects(area) && (self.part || reaches(area, self.position))
    }
}

#[derive(Clone, Debug)]
pub struct CartOccupant {
    pub command_successes: Option<i32>,
    pub cargo: Option<CartCargo>,
}

#[derive(Clone, Debug)]
pub enum CartCargo {
    Signal(i32),
    Packed(SlotItems),
}

#[derive(Default)]
pub struct Occupants {
    all: Vec<Occupant>,
    carts: Vec<Occupant>,
    uncounted: bool,
}

pub(in crate::world) fn senses_occupants(block: Block) -> bool {
    matches!(block.redstone_rule(), RedstoneRule::Tripwire | RedstoneRule::Plate | RedstoneRule::Button)
}

impl Occupants {
    pub fn count_all(&mut self, count: impl FnOnce(&mut Vec<Occupant>)) {
        self.all.clear();
        count(&mut self.all);
        self.uncounted = false;
    }

    pub fn count_carts(&mut self, count: impl FnOnce(&mut Vec<Occupant>)) {
        self.all.clear();
        self.carts.clear();
        count(&mut self.carts);
        self.uncounted = true;
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.carts.clear();
        self.uncounted = false;
    }

    pub(in crate::world) fn is_uncounted(&self) -> bool {
        self.uncounted
    }

    fn count(&self, area: &Aabb, living_only: bool) -> usize {
        let found = self.found(*area).filter(|occupant| !occupant.part && (!living_only || occupant.living));
        found.map(|occupant| if living_only { 1 } else { 1 + occupant.parts }).sum()
    }

    fn found(&self, area: Aabb) -> impl Iterator<Item = &Occupant> + '_ {
        self.all.iter().filter(move |occupant| occupant.is_in(&area))
    }

    fn any(&self, area: &Aabb) -> bool {
        self.found(*area).next().is_some()
    }

    pub fn first_arrow(&self, area: &Aabb) -> Option<Source> {
        self.found(*area).find_map(|occupant| occupant.arrow)
    }

    pub fn carts(&self, area: Aabb) -> impl Iterator<Item = &CartOccupant> + '_ {
        self.carts.iter().filter(move |occupant| occupant.is_in(&area)).filter_map(|occupant| occupant.cart.as_ref())
    }
}

impl Level {
    pub fn step_on_plate(&mut self, pos: Pos, state: BlockState, occupants: &Occupants, source: Source) {
        if self.block(pos) == state && plate_signal(state) == 0 {
            self.check_plate((pos, state), 0, occupants, Some(source));
        }
    }

    pub(in crate::world) fn plate_tick(&mut self, state: BlockState, pos: Pos) {
        let signal = plate_signal(state);
        if signal > 0 {
            let occupants = std::mem::take(&mut self.occupants);
            self.check_plate((pos, state), signal, &occupants, None);
            self.occupants = occupants;
        }
    }

    fn check_plate(&mut self, (pos, state): (Pos, BlockState), old: i32, occupants: &Occupants, source: Option<Source>) {
        let plate = state.block().plate();
        let signal = plate_strength(pos, plate, occupants);
        let (was_pressed, pressed) = (old > 0, signal > 0);
        if old != signal {
            let changed = match plate.kind {
                PlateKind::Weighted => with(state, POWER, &signal.to_string()),
                _ => with(state, POWERED, if pressed { "true" } else { "false" }),
            };
            self.set_block(pos, changed, UPDATE_CLIENTS);
            self.update_plate_neighbors(pos, state.block());
        }
        if !pressed && was_pressed {
            self.play_sound(plate.click_off as u32, pos, CLICK_VOLUME, CLICK_PITCH);
            self.block_game_event(BLOCK_DEACTIVATE, pos, Context::of(source, None));
        } else if pressed && !was_pressed {
            self.play_sound(plate.click_on as u32, pos, CLICK_VOLUME, CLICK_PITCH);
            self.block_game_event(BLOCK_ACTIVATE, pos, Context::of(source, None));
        }
        if pressed {
            self.schedule_tick(pos, state.block(), plate.pressed_ticks);
        }
    }

    pub fn step_on_wire(&mut self, pos: Pos, state: BlockState) {
        let powered = super::interaction::is_true(state, POWERED);
        if self.block(pos) == state && !powered && !self.has_scheduled_tick(pos, state.block()) {
            self.update_wire_pressed(pos, true);
        }
    }

    pub(in crate::world) fn wire_occupied(&self, pos: Pos) -> bool {
        let state = self.block(pos);
        let bounds = outline_shape(state, self, pos, &CollisionContext::empty()).bounds().moved_to_block(pos);
        self.occupants.any(&bounds)
    }
}

fn plate_strength(pos: Pos, plate: calcite_data::Plate, occupants: &Occupants) -> i32 {
    let low = pos.map(f64::from);
    let area = Aabb::new([low[0] + TOUCH_MIN, low[1], low[2] + TOUCH_MIN], [low[0] + TOUCH_MAX, low[1] + TOUCH_TOP, low[2] + TOUCH_MAX]);
    match plate.kind {
        PlateKind::Weighted => {
            let count = occupants.count(&area, false).min(plate.max_weight as usize) as i32;
            if count == 0 {
                return 0;
            }
            let percent = count.min(plate.max_weight) as f32 / plate.max_weight as f32;
            (percent * MAX_SIGNAL).ceil() as i32
        }
        PlateKind::Mobs => i32::from(occupants.count(&area, true) > 0) * MAX_SIGNAL as i32,
        _ => i32::from(occupants.count(&area, false) > 0) * MAX_SIGNAL as i32,
    }
}
