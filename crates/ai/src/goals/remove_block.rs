use calcite_random::RandomSource;

use super::move_to_block::MoveToBlock;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::selector::{Goal, reduced_tick_delay};

const SEARCH_RANGE: i32 = 24;
const WAIT_AFTER_FOUND: i32 = 20;
const RECALCULATE_EVERY: i32 = 40;
const BOUNCE: f64 = 0.3;
const PROGRESS_SOUND_EVERY: i32 = 6;
const REMOVE_AFTER: i32 = 60;
const POOF_COUNT: usize = 20;
const POOF_SPREAD: f64 = 0.02;
const CRUMB_SPREAD: f64 = 0.08;
const FALL_DISTANCE_AFTER: f64 = 1.0;

pub trait BlockRemoverView: MobView {
    fn mob_griefing(&self) -> bool;

    fn is_block_to_remove(&self, block: [i32; 3]) -> bool;

    fn may_hold_removal_target(&self, _from: [i32; 3], _to: [i32; 3]) -> bool {
        true
    }

    fn removal_targets(&self) -> impl Fn([i32; 3]) -> bool + '_;

    fn set_delta_y(&mut self, y: f64);

    fn set_fall_distance(&mut self, distance: f64);

    fn crumbs(&mut self, block: [i32; 3], spread: [f64; 3]);

    fn progress_sound(&mut self, block: [i32; 3]);

    fn remove_block(&mut self, block: [i32; 3], poofs: Vec<[f64; 3]>);
}

pub struct RemoveBlockGoal {
    seek: MoveToBlock,
    ticks_since_reached_goal: i32,
}

impl RemoveBlockGoal {
    pub fn new(speed: f64, vertical_search_range: i32, accepted_distance: f64) -> RemoveBlockGoal {
        RemoveBlockGoal {
            seek: MoveToBlock::new(speed, SEARCH_RANGE, vertical_search_range).accepting(accepted_distance),
            ticks_since_reached_goal: 0,
        }
    }

    fn block_near<C: BlockRemoverView>(mob: &C, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
        [[x, y, z], [x, y - 1, z], [x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1], [x, y - 2, z]]
            .into_iter()
            .find(|&block| mob.is_block_to_remove(block))
    }
}

impl<C: BlockRemoverView> Goal<C> for RemoveBlockGoal {
    fn debug_name(&self) -> &'static str {
        "ZombieAttackTurtleEggGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.mob_griefing() {
            return false;
        }
        if self.seek.next_start_tick > 0 {
            self.seek.next_start_tick -= 1;
            return false;
        }
        let (from, to) = self.seek.reach(mob);
        let found = mob.may_hold_removal_target(from, to) && {
            let valid = mob.removal_targets();
            self.seek.find_nearest_block(mob, |_, block| valid(block))
        };
        if found {
            self.seek.next_start_tick = reduced_tick_delay(WAIT_AFTER_FOUND);
            return true;
        }
        self.seek.next_start_tick = MoveToBlock::draw_next_start_tick(mob);
        false
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.seek.within_tries() && mob.removal_targets()(self.seek.block)
    }

    fn start(&mut self, mob: &mut C) {
        self.seek.start(mob);
        self.ticks_since_reached_goal = 0;
    }

    fn stop(&mut self, mob: &mut C) {
        mob.set_fall_distance(FALL_DISTANCE_AFTER);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        let [x, y, z] = self.seek.block;
        self.seek.tick(mob, [x, y + 1, z], |ticks| ticks % RECALCULATE_EVERY == 0);
        let near = RemoveBlockGoal::block_near(mob, mob.body().position().map(|axis| axis.floor() as i32));
        let (true, Some(target)) = (self.seek.reached_target, near) else {
            return;
        };
        if self.ticks_since_reached_goal > 0 {
            mob.set_delta_y(BOUNCE);
            let random = mob.random();
            let spread = [0; 3].map(|_| f64::from(random.next_float() - 0.5) * CRUMB_SPREAD);
            mob.crumbs(target, spread);
        }
        if self.ticks_since_reached_goal % 2 == 0 {
            mob.set_delta_y(-BOUNCE);
            if self.ticks_since_reached_goal % PROGRESS_SOUND_EVERY == 0 {
                mob.progress_sound(self.seek.block);
            }
        }
        if self.ticks_since_reached_goal > REMOVE_AFTER {
            let random = mob.random();
            let poofs = (0..POOF_COUNT)
                .map(|_| [0; 3].map(|_| random.next_gaussian() * POOF_SPREAD))
                .collect();
            mob.remove_block(target, poofs);
        }
        self.ticks_since_reached_goal += 1;
    }
}
