use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, FluidState, FluidType, LiquidContainer};
use calcite_random::RandomSource;

use crate::world::pos_hash::PosMap;
use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_LIMIT, named};
use super::{HORIZONTAL, LAVA};

const NO_SLOPE: i32 = 1000;
const FULL_AMOUNT: u8 = 8;
const FALLING_SPREAD: i32 = 7;
const LAVA_SLOWDOWN: i32 = 4;
const LAVA_SLOWDOWN_CHANCE: i32 = 4;
const LAVA_REPLACEABLE_HEIGHT: f32 = 0.444_444_45;
const SPREAD_ORDER: [Direction; 4] = [Direction::North, Direction::South, Direction::West, Direction::East];

static STONE: LazyLock<Block> = LazyLock::new(|| named("minecraft:stone"));

#[derive(Default)]
struct SpreadContext {
    states: PosMap<Pos, BlockState>,
    holes: PosMap<Pos, bool>,
}

impl Level {
    pub(super) fn flow_tick(&mut self, pos: Pos, mut state: BlockState, mut fluid: FluidState) {
        let kind = fluid.kind();
        if !fluid.is_source() {
            let new = self.new_liquid(kind, pos, self.block(pos));
            let delay = self.spread_delay(pos, fluid, new);
            if new.is_empty() {
                fluid = new;
                state = BlockState::AIR;
                self.set_block(pos, state, UPDATE_ALL);
            } else if new != fluid {
                fluid = new;
                state = fluid.legacy_block();
                self.set_block(pos, state, UPDATE_ALL);
                self.schedule_fluid_tick(pos, fluid.kind(), delay);
            }
        }
        self.spread(kind, pos, state, fluid);
    }

    fn spread_delay(&mut self, pos: Pos, old: FluidState, new: FluidState) -> i32 {
        let delay = self.fluid_tick_delay(old.kind());
        if old.kind() != *LAVA {
            return delay;
        }
        let rises = !old.is_empty()
            && !new.is_empty()
            && !old.is_falling()
            && !new.is_falling()
            && self.fluid_height(new, pos) > self.fluid_height(old, pos);
        if rises && self.random.next_int_bounded(LAVA_SLOWDOWN_CHANCE) != 0 { delay * LAVA_SLOWDOWN } else { delay }
    }

    pub(crate) fn fluid_height(&self, fluid: FluidState, pos: Pos) -> f32 {
        if fluid.is_empty() {
            return 0.0;
        }
        if fluid.kind() == self.fluid(Direction::Up.relative(pos)).kind() { 1.0 } else { fluid.own_height() }
    }

    fn spread(&mut self, kind: FluidType, pos: Pos, state: BlockState, fluid: FluidState) {
        if fluid.is_empty() {
            return;
        }
        let below = Direction::Down.relative(pos);
        let below_state = self.block(below);
        let below_fluid = below_state.fluid_state();
        if self.can_maybe_pass_through(kind, pos, state, Direction::Down, below_state, below_fluid) {
            let new_below = self.new_liquid(kind, below, below_state);
            if self.can_be_replaced_with(below_fluid, below, new_below, Direction::Down)
                && can_hold_specific_fluid(below_state, new_below)
            {
                self.spread_to(kind, below, below_state, Direction::Down, new_below);
                if self.source_neighbor_count(kind, pos) >= 3 {
                    self.spread_to_sides(kind, pos, fluid, state);
                }
                return;
            }
        }
        if fluid.is_source() || !self.is_water_hole(kind, pos, state, below_state) {
            self.spread_to_sides(kind, pos, fluid, state);
        }
    }

    fn spread_to_sides(&mut self, kind: FluidType, pos: Pos, fluid: FluidState, state: BlockState) {
        let mut neighbor = i32::from(fluid.amount()) - self.drop_off(kind);
        if fluid.is_falling() {
            neighbor = FALLING_SPREAD;
        }
        if neighbor <= 0 {
            return;
        }
        let spreads = self.find_spread(kind, pos, state);
        for direction in SPREAD_ORDER {
            if let Some(target) = spreads[direction as usize - 2] {
                let neighbor_pos = direction.relative(pos);
                let neighbor_state = self.block(neighbor_pos);
                self.spread_to(kind, neighbor_pos, neighbor_state, direction, target);
            }
        }
    }

    fn new_liquid(&self, kind: FluidType, pos: Pos, state: BlockState) -> FluidState {
        let mut highest = 0;
        let mut sources = 0;
        for direction in HORIZONTAL {
            let neighbor = self.block(direction.relative(pos));
            let fluid = neighbor.fluid_state();
            if fluid.kind() == kind && self.can_pass_through_wall(direction, pos, state, neighbor) {
                if fluid.is_source() {
                    sources += 1;
                }
                highest = highest.max(i32::from(fluid.amount()));
            }
        }
        if sources >= 2 && self.can_convert_to_source(kind) {
            let below = self.block(Direction::Down.relative(pos));
            if below.is_solid() || is_source_of(kind, below.fluid_state()) {
                return kind.source_state();
            }
        }
        let above = self.block(Direction::Up.relative(pos));
        let above_fluid = above.fluid_state();
        if !above_fluid.is_empty() && above_fluid.kind() == kind && self.can_pass_through_wall(Direction::Up, pos, state, above) {
            return kind.flowing_state(FULL_AMOUNT);
        }
        let amount = highest - self.drop_off(kind);
        if amount <= 0 { FluidState::EMPTY } else { kind.flowing_state(amount as u8) }
    }

    fn spread_to(&mut self, kind: FluidType, pos: Pos, state: BlockState, direction: Direction, target: FluidState) {
        if direction == Direction::Down && kind == *LAVA && self.fluid(pos).kind().is_water() {
            if state.is_liquid_block() {
                self.set_block(pos, STONE.default_state(), UPDATE_ALL);
            }
            self.fizz(pos);
            return;
        }
        if state.block().liquid_container() != LiquidContainer::None {
            self.place_liquid(pos, state, target);
            return;
        }
        if !state.is_air() {
            if kind == *LAVA {
                self.fizz(pos);
            }
            self.destroy_block(pos, true, UPDATE_LIMIT);
        }
        self.set_block(pos, target.legacy_block(), UPDATE_ALL);
    }

    fn slope_distance(&self, kind: FluidType, pos: Pos, pass: i32, from: Direction, state: BlockState, context: &mut SpreadContext) -> i32 {
        let mut lowest = NO_SLOPE;
        for direction in HORIZONTAL {
            if direction == from {
                continue;
            }
            let test = direction.relative(pos);
            let test_state = *context.states.entry(test).or_insert_with(|| self.block(test));
            if !self.can_pass_through(kind, pos, state, direction, test_state) {
                continue;
            }
            if self.is_hole(kind, test, context) {
                return pass;
            }
            if pass < self.slope_find_distance(kind) {
                lowest = lowest.min(self.slope_distance(kind, test, pass + 1, direction.opposite(), test_state, context));
            }
        }
        lowest
    }

    fn is_hole(&self, kind: FluidType, pos: Pos, context: &mut SpreadContext) -> bool {
        if let Some(&hole) = context.holes.get(&pos) {
            return hole;
        }
        let state = *context.states.entry(pos).or_insert_with(|| self.block(pos));
        let hole = self.is_water_hole(kind, pos, state, self.block(Direction::Down.relative(pos)));
        context.holes.insert(pos, hole);
        hole
    }

    fn is_water_hole(&self, kind: FluidType, pos: Pos, top: BlockState, bottom: BlockState) -> bool {
        if !self.can_pass_through_wall(Direction::Down, pos, top, bottom) {
            return false;
        }
        bottom.fluid_state().kind() == kind || can_hold_fluid(bottom, kind.flowing_state(FULL_AMOUNT))
    }

    fn can_pass_through(&self, kind: FluidType, pos: Pos, source: BlockState, direction: Direction, test: BlockState) -> bool {
        self.can_maybe_pass_through(kind, pos, source, direction, test, test.fluid_state())
            && can_hold_specific_fluid(test, kind.flowing_state(FULL_AMOUNT))
    }

    fn can_maybe_pass_through(&self, kind: FluidType, pos: Pos, source: BlockState, direction: Direction, test: BlockState, test_fluid: FluidState) -> bool {
        !is_source_of(kind, test_fluid) && can_hold_any_fluid(test) && self.can_pass_through_wall(direction, pos, source, test)
    }

    fn source_neighbor_count(&self, kind: FluidType, pos: Pos) -> usize {
        HORIZONTAL
            .into_iter()
            .filter(|direction| is_source_of(kind, self.fluid(direction.relative(pos))))
            .count()
    }

    fn find_spread(&self, kind: FluidType, pos: Pos, state: BlockState) -> [Option<FluidState>; 4] {
        let mut lowest = NO_SLOPE;
        let mut result = [None; 4];
        let mut context: Option<SpreadContext> = None;
        for direction in HORIZONTAL {
            let test = direction.relative(pos);
            let test_state = self.block(test);
            let test_fluid = test_state.fluid_state();
            if !self.can_maybe_pass_through(kind, pos, state, direction, test_state, test_fluid) {
                continue;
            }
            let new = self.new_liquid(kind, test, test_state);
            if !can_hold_specific_fluid(test_state, new) {
                continue;
            }
            let context = context.get_or_insert_with(SpreadContext::default);
            let distance = if self.is_hole(kind, test, context) {
                0
            } else {
                self.slope_distance(kind, test, 1, direction.opposite(), test_state, context)
            };
            if distance < lowest {
                result = [None; 4];
            }
            if distance <= lowest {
                if self.can_be_replaced_with(test_fluid, test, new, direction) {
                    result[direction as usize - 2] = Some(new);
                }
                lowest = distance;
            }
        }
        result
    }

    fn can_be_replaced_with(&self, fluid: FluidState, pos: Pos, other: FluidState, direction: Direction) -> bool {
        if fluid.is_empty() {
            true
        } else if fluid.kind() == *LAVA {
            self.fluid_height(fluid, pos) >= LAVA_REPLACEABLE_HEIGHT && other.kind().is_water()
        } else {
            direction == Direction::Down && !other.kind().is_water()
        }
    }

    fn drop_off(&self, kind: FluidType) -> i32 {
        kind.drop_off(self.dimension_flag(calcite_data::env_ids::FAST_LAVA))
    }

    fn slope_find_distance(&self, kind: FluidType) -> i32 {
        kind.slope_find_distance(self.dimension_flag(calcite_data::env_ids::FAST_LAVA))
    }
}

fn is_source_of(kind: FluidType, fluid: FluidState) -> bool {
    fluid.kind() == kind && fluid.is_source()
}

fn can_hold_any_fluid(state: BlockState) -> bool {
    state.block().liquid_container() != LiquidContainer::None || state.block().is_washed_away_by_fluids()
}

fn can_hold_fluid(state: BlockState, fluid: FluidState) -> bool {
    can_hold_any_fluid(state) && can_hold_specific_fluid(state, fluid)
}

fn can_hold_specific_fluid(state: BlockState, fluid: FluidState) -> bool {
    state.block().liquid_container() == LiquidContainer::None || super::containers::can_place_liquid(state, fluid, false)
}
