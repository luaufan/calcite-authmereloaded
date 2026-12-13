use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, HolderSet};
use calcite_physics::SupportType;
use calcite_worldgen::feature::LevelReader;
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::traits::{burn_odds, ignite_odds, ignited_by_lava};

use super::Level;
use super::blocks::{Pos, UPDATE_ALL};
use super::interaction::{is_true, value, with};
use super::portal::{X, Z, create_portal_blocks, find_empty_portal_shape, is_frame};
use super::tags::block_tag;
use super::tnt::is_tnt;

const AGE: &str = "age";
const WATERLOGGED: &str = "waterlogged";
const PORTAL_DIMENSIONS: [&str; 2] = ["minecraft:overworld", "minecraft:the_nether"];
const BLOCKS_LAVA_FIRE_SPREAD: &str = "minecraft:blocks_lava_fire_spread";
const MAX_AGE: i32 = 15;
const TICK_DELAY: i32 = 30;
const TICK_SPREAD: i32 = 10;
const UPDATE_QUIETLY: u32 = 260;
const BURN_OUT_SIDES: i32 = 300;
const BURN_OUT_VERTICAL: i32 = 250;
const INCREASED_BURN_OUT: i32 = -50;
const SPREAD_RATE: i32 = 100;
const SPREAD_BASE: i32 = 40;
const DIFFICULTY_SPREAD: i32 = 7;
const AGE_DAMPING: i32 = 30;
const RAIN_CHANCE: f32 = 0.2;
const RAIN_CHANCE_PER_AGE: f32 = 0.03;
const BURN_OUT_ODDS: i32 = 5;
const BURN_OUT_DAMPING: i32 = 10;

pub struct FireRules {
    pub difficulty: i32,
    pub spread_radius: i32,
    pub players: Vec<[f64; 3]>,
    pub tnt_explodes: bool,
}

impl Default for FireRules {
    fn default() -> FireRules {
        FireRules { difficulty: 0, spread_radius: -1, players: Vec::new(), tnt_explodes: true }
    }
}

struct Known {
    fire: Block,
}

fn known() -> &'static Known {
    static KNOWN: LazyLock<Known> = LazyLock::new(|| {
        let block = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is a vanilla block"));
        Known { fire: block("minecraft:fire") }
    });
    &KNOWN
}

fn age(state: BlockState) -> i32 {
    value(state, AGE).and_then(|age| age.parse().ok()).unwrap_or(0)
}

fn state_ignite_odds(state: BlockState) -> i32 {
    if is_true(state, WATERLOGGED) { 0 } else { ignite_odds(state.block()) }
}

fn state_burn_odds(state: BlockState) -> i32 {
    if is_true(state, WATERLOGGED) { 0 } else { burn_odds(state.block()) }
}

fn can_burn(state: BlockState) -> bool {
    state_ignite_odds(state) > 0
}

impl Level {
    pub fn can_spread_fire_around(&self, [x, y, z]: Pos) -> bool {
        let radius = self.fire.spread_radius;
        let target = [f64::from(x), f64::from(y), f64::from(z)];
        radius == -1
            || self.fire.players.iter().any(|player| {
                let distance: f64 = player.iter().zip(target).map(|(from, to)| (from - to) * (from - to)).sum();
                distance.sqrt() < f64::from(radius)
            })
    }

    pub fn fire_state(&self, pos: Pos) -> BlockState {
        calcite_worldgen::feature::shape::fire_state(self, pos)
    }

    fn fire_with_age(&self, pos: Pos, age: i32) -> BlockState {
        let state = self.fire_state(pos);
        if state.block() == known().fire { with(state, AGE, &age.to_string()) } else { state }
    }

    fn valid_fire_location(&self, pos: Pos) -> bool {
        Direction::ALL.iter().any(|direction| can_burn(self.block(direction.relative(pos))))
    }

    pub fn can_place_fire(&mut self, pos: Pos, forward: Direction) -> bool {
        if !self.block(pos).is_air() {
            return false;
        }
        let state = self.fire_state(pos);
        self.is_in_valid_bounds(pos) && self.fire_can_survive(state, pos) || self.is_portal(pos, forward)
    }

    pub(in crate::world) fn fire_can_survive(&self, state: BlockState, pos: Pos) -> bool {
        can_survive(state, self, pos)
    }

    fn in_portal_dimension(&self) -> bool {
        PORTAL_DIMENSIONS.contains(&self.name.as_str())
    }

    fn is_portal(&mut self, pos: Pos, forward: Direction) -> bool {
        if !self.in_portal_dimension() || !Direction::ALL.iter().any(|direction| is_frame(self.block(direction.relative(pos)))) {
            return false;
        }
        let axis = if forward.is_horizontal() {
            forward.counter_clockwise().axis()
        } else if self.random.next_int_bounded(2) == 0 {
            X
        } else {
            Z
        };
        find_empty_portal_shape(self, pos, axis).is_some()
    }

    fn light_portal(&mut self, pos: Pos) -> bool {
        if !self.in_portal_dimension() {
            return false;
        }
        let Some(shape) = find_empty_portal_shape(self, pos, X) else {
            return false;
        };
        create_portal_blocks(&shape, self);
        true
    }

    fn fire_survives(&self, pos: Pos) -> bool {
        can_survive(known().fire.default_state(), self, pos)
    }

    pub(in crate::world) fn fire_placed(&mut self, state: BlockState, pos: Pos, old: BlockState) {
        if old.block() != state.block() && !self.light_portal(pos) && !self.fire_survives(pos) {
            self.remove_block(pos);
        }
        let delay = TICK_DELAY + self.random.next_int_bounded(TICK_SPREAD);
        self.schedule_tick(pos, known().fire, delay);
    }

    pub(in crate::world) fn soul_fire_placed(&mut self, state: BlockState, pos: Pos, old: BlockState) {
        if old.block() != state.block() && !self.light_portal(pos) && !can_survive(state, self, pos) {
            self.remove_block(pos);
        }
    }

    fn is_near_rain(&self, pos: Pos) -> bool {
        self.is_raining_at(pos)
            || [Direction::West, Direction::East, Direction::North, Direction::South]
                .iter()
                .any(|direction| self.is_raining_at(direction.relative(pos)))
    }

    fn increased_fire_burnout(&self, pos: Pos) -> bool {
        self.block_flag(calcite_data::env_ids::INCREASED_FIRE_BURNOUT, pos)
    }

    fn infiniburn(&self, state: BlockState) -> bool {
        match self.dimension_type.infiniburn {
            HolderSet::Tag(tag) => block_tag(tag).contains(state),
            HolderSet::Direct(blocks) => blocks.contains(&u32::from(state.block().id())),
        }
    }

    pub(in crate::world) fn fire_tick(&mut self, state: BlockState, pos: Pos) {
        let delay = TICK_DELAY + self.random.next_int_bounded(TICK_SPREAD);
        self.schedule_tick(pos, known().fire, delay);
        if !self.can_spread_fire_around(pos) {
            return;
        }
        if !self.fire_survives(pos) {
            self.remove_block(pos);
        }
        let below = Direction::Down.relative(pos);
        let infiniburn = self.infiniburn(self.block(below));
        let age = age(state);
        if !infiniburn
            && self.weather.is_raining()
            && self.is_near_rain(pos)
            && self.random.next_float() < RAIN_CHANCE + age as f32 * RAIN_CHANCE_PER_AGE
        {
            self.remove_block(pos);
            return;
        }
        let new_age = MAX_AGE.min(age + self.random.next_int_bounded(3) / 2);
        if age != new_age {
            self.set_block(pos, with(state, AGE, &new_age.to_string()), UPDATE_QUIETLY);
        }
        if !infiniburn {
            if !self.valid_fire_location(pos) {
                if !self.face_sturdy(self.block(below), below, Direction::Up, SupportType::Full) || age > 3 {
                    self.remove_block(pos);
                }
                return;
            }
            if age == MAX_AGE && self.random.next_int_bounded(4) == 0 && !can_burn(self.block(below)) {
                self.remove_block(pos);
                return;
            }
        }
        let increased = self.increased_fire_burnout(pos);
        let extra = if increased { INCREASED_BURN_OUT } else { 0 };
        for (direction, chance) in [
            (Direction::East, BURN_OUT_SIDES),
            (Direction::West, BURN_OUT_SIDES),
            (Direction::Down, BURN_OUT_VERTICAL),
            (Direction::Up, BURN_OUT_VERTICAL),
            (Direction::North, BURN_OUT_SIDES),
            (Direction::South, BURN_OUT_SIDES),
        ] {
            self.check_burn_out(direction.relative(pos), chance + extra, age);
        }
        self.spread_fire(pos, age, increased);
    }

    fn spread_fire(&mut self, [x, y, z]: Pos, age: i32, increased: bool) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in -1..=4 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let rate = if dy > 1 { SPREAD_RATE + (dy - 1) * SPREAD_RATE } else { SPREAD_RATE };
                    let target = [x + dx, y + dy, z + dz];
                    let ignite = self.ignite_odds_at(target);
                    if ignite <= 0 {
                        continue;
                    }
                    let mut odds = (ignite + SPREAD_BASE + self.fire.difficulty * DIFFICULTY_SPREAD) / (age + AGE_DAMPING);
                    if increased {
                        odds /= 2;
                    }
                    if odds > 0
                        && self.random.next_int_bounded(rate) <= odds
                        && (!self.weather.is_raining() || !self.is_near_rain(target))
                    {
                        let spread_age = MAX_AGE.min(age + self.random.next_int_bounded(5) / 4);
                        let fire = self.fire_with_age(target, spread_age);
                        self.set_block(target, fire, UPDATE_ALL);
                    }
                }
            }
        }
    }

    fn ignite_odds_at(&self, pos: Pos) -> i32 {
        if !self.is_empty_block(pos) {
            return 0;
        }
        Direction::ALL.iter().map(|direction| state_ignite_odds(self.block(direction.relative(pos)))).max().unwrap_or(0)
    }

    fn check_burn_out(&mut self, pos: Pos, chance: i32, age: i32) {
        let odds = state_burn_odds(self.block(pos));
        if self.random.next_int_bounded(chance) >= odds {
            return;
        }
        let burnt = self.block(pos).block();
        if self.random.next_int_bounded(age + BURN_OUT_DAMPING) < BURN_OUT_ODDS && !self.is_raining_at(pos) {
            let new_age = (age + self.random.next_int_bounded(5) / 4).min(MAX_AGE);
            let fire = self.fire_with_age(pos, new_age);
            self.set_block(pos, fire, UPDATE_ALL);
        } else {
            self.remove_block(pos);
        }
        if is_tnt(burnt) {
            self.prime_tnt(pos);
        }
    }

    pub(in crate::world) fn lava_random_tick(&mut self, pos: Pos) {
        if !self.can_spread_fire_around(pos) {
            return;
        }
        let passes = self.random.next_int_bounded(3);
        if passes > 0 {
            let mut target = pos;
            for _ in 0..passes {
                let dx = self.random.next_int_bounded(3) - 1;
                let dz = self.random.next_int_bounded(3) - 1;
                target = [target[0] + dx, target[1] + 1, target[2] + dz];
                if !self.is_loaded(target) {
                    return;
                }
                let state = self.block(target);
                if state.is_air() {
                    if Direction::ALL.iter().any(|direction| self.lava_ignites(direction.relative(target))) {
                        let fire = self.fire_state(target);
                        self.set_block(target, fire, UPDATE_ALL);
                        return;
                    }
                } else if block_tag(BLOCKS_LAVA_FIRE_SPREAD).contains(state) {
                    return;
                }
            }
        } else {
            for _ in 0..3 {
                let dx = self.random.next_int_bounded(3) - 1;
                let dz = self.random.next_int_bounded(3) - 1;
                let target = [pos[0] + dx, pos[1], pos[2] + dz];
                if !self.is_loaded(target) {
                    return;
                }
                let above = Direction::Up.relative(target);
                if self.is_empty_block(above) && self.lava_ignites(target) {
                    let fire = self.fire_state(target);
                    self.set_block(above, fire, UPDATE_ALL);
                }
            }
        }
    }

    fn lava_ignites(&self, pos: Pos) -> bool {
        (!self.is_inside_build_height(pos[1]) || self.has_chunk_at(pos)) && ignited_by_lava(self.block(pos).block())
    }
}
