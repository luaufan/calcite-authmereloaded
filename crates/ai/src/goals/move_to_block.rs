use calcite_random::RandomSource;

use super::random_pos::within_home;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::selector::{Goal, reduced_tick_delay};

const STAY_TICKS: i32 = 1200;
const GIVE_UP_TICKS: i32 = 1200;
const INTERVAL_TICKS: i32 = 200;
const ACCEPTED_DISTANCE: f64 = 1.0;
const CENTER: f64 = 0.5;
const STRIDER_SEARCH: i32 = 8;
const STRIDER_VERTICAL_SEARCH: i32 = 2;
const STRIDER_RECALCULATE_TICKS: i32 = 20;

pub trait LavaSeekerView: MobView {
    fn is_lava_target(&self, block: [i32; 3]) -> bool;
}

pub struct MoveToBlock {
    speed_modifier: f64,
    search_range: i32,
    vertical_search_range: i32,
    vertical_search_start: i32,
    accepted_distance: f64,
    pub next_start_tick: i32,
    try_ticks: i32,
    max_stay_ticks: i32,
    pub reached_target: bool,
    pub block: [i32; 3],
}

impl MoveToBlock {
    pub fn new(speed_modifier: f64, search_range: i32, vertical_search_range: i32) -> MoveToBlock {
        MoveToBlock {
            speed_modifier,
            search_range,
            vertical_search_range,
            vertical_search_start: 0,
            accepted_distance: ACCEPTED_DISTANCE,
            next_start_tick: 0,
            try_ticks: 0,
            max_stay_ticks: 0,
            reached_target: false,
            block: [0; 3],
        }
    }

    pub fn accepting(self, accepted_distance: f64) -> MoveToBlock {
        MoveToBlock { accepted_distance, ..self }
    }

    pub fn starting_vertically_at(self, vertical_search_start: i32) -> MoveToBlock {
        MoveToBlock { vertical_search_start, ..self }
    }

    pub fn try_ticks(&self) -> i32 {
        self.try_ticks
    }

    pub fn draw_next_start_tick<C: MobView>(mob: &mut C) -> i32 {
        reduced_tick_delay(INTERVAL_TICKS + mob.random().next_int_bounded(INTERVAL_TICKS))
    }

    pub fn can_use<C: MobView>(&mut self, mob: &mut C, valid: impl FnMut(&C, [i32; 3]) -> bool) -> bool {
        if self.next_start_tick > 0 {
            self.next_start_tick -= 1;
            return false;
        }
        self.next_start_tick = MoveToBlock::draw_next_start_tick(mob);
        self.find_nearest_block(mob, valid)
    }

    pub fn within_tries(&self) -> bool {
        self.try_ticks >= -self.max_stay_ticks && self.try_ticks <= GIVE_UP_TICKS
    }

    pub fn start<C: MobView>(&mut self, mob: &mut C) {
        let [x, y, z] = self.block.map(f64::from);
        mob.move_to([x + CENTER, y + 1.0, z + CENTER], self.speed_modifier);
        self.try_ticks = 0;
        let bound = mob.random().next_int_bounded(STAY_TICKS) + STAY_TICKS;
        self.max_stay_ticks = mob.random().next_int_bounded(bound) + STAY_TICKS;
    }

    pub fn tick<C: MobView>(&mut self, mob: &mut C, target: [i32; 3], recalculate: impl Fn(i32) -> bool) {
        let position = mob.body().position();
        let [x, y, z] = target.map(f64::from);
        let (dx, dy, dz) = (x + CENTER - position[0], y + CENTER - position[1], z + CENTER - position[2]);
        if dx * dx + dy * dy + dz * dz >= self.accepted_distance * self.accepted_distance {
            self.reached_target = false;
            self.try_ticks += 1;
            if recalculate(self.try_ticks) {
                mob.move_to([x + CENTER, y, z + CENTER], self.speed_modifier);
            }
        } else {
            self.reached_target = true;
            self.try_ticks -= 1;
        }
    }

    pub fn reach<C: MobView>(&self, mob: &C) -> ([i32; 3], [i32; 3]) {
        let [x, y, z] = mob.body().block_position();
        let (across, up) = (self.search_range, self.vertical_search_range.max(self.vertical_search_start.abs()));
        ([x - across, y - up - 1, z - across], [x + across, y + up, z + across])
    }

    pub fn find_nearest_block<C: MobView>(&mut self, mob: &C, mut valid: impl FnMut(&C, [i32; 3]) -> bool) -> bool {
        let [mx, my, mz] = mob.body().block_position();
        let mut y = self.vertical_search_start;
        while y <= self.vertical_search_range {
            for r in 0..self.search_range {
                let mut x = 0;
                while x <= r {
                    let mut z = if x < r && x > -r { r } else { 0 };
                    while z <= r {
                        let block = [mx + x, my + y - 1, mz + z];
                        if within_home(mob, block) && valid(mob, block) {
                            self.block = block;
                            return true;
                        }
                        z = if z > 0 { -z } else { 1 - z };
                    }
                    x = if x > 0 { -x } else { 1 - x };
                }
            }
            y = if y > 0 { -y } else { 1 - y };
        }
        false
    }
}

pub struct StriderGoToLavaGoal {
    seek: MoveToBlock,
}

impl StriderGoToLavaGoal {
    pub fn new(speed_modifier: f64) -> StriderGoToLavaGoal {
        StriderGoToLavaGoal {
            seek: MoveToBlock::new(speed_modifier, STRIDER_SEARCH, STRIDER_VERTICAL_SEARCH),
        }
    }
}

impl<C: LavaSeekerView> Goal<C> for StriderGoToLavaGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.in_lava() && self.seek.can_use(mob, C::is_lava_target)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.in_lava() && mob.is_lava_target(self.seek.block)
    }

    fn start(&mut self, mob: &mut C) {
        self.seek.start(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        let target = self.seek.block;
        self.seek.tick(mob, target, |ticks| ticks % STRIDER_RECALCULATE_TICKS == 0);
    }
}
