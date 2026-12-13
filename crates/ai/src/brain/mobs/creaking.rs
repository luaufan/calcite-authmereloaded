use crate::brain::Activity;
use crate::brain::behavior::{BrainView, Conditions, Task};
use crate::brain::behaviors::Swim;
use crate::brain::keys::NEAREST_VISIBLE_ATTACKABLE_PLAYERS;
use crate::brain::memory::Entities;
use crate::brain::view::BrainMob;
use crate::combat::{CombatView, can_attack};

pub const SWIM_CHANCE: f32 = 0.8;
pub const LOOK_DURATION: (i32, i32) = (45, 90);
pub const IDLE_SPEED: f32 = 0.3;
pub const LOOK_DISTANCE: f32 = 8.0;
pub const LOOK_INTERVAL: (i32, i32) = (30, 60);
pub const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
pub const IDLE_DURATION: (i32, i32) = (30, 60);
pub const FIGHT_SPEED: f32 = 1.0;
pub const ATTACK_INTERVAL: i32 = 40;
const ACTIVITY_ORDER: [Activity; 2] = [Activity::Fight, Activity::Idle];

pub trait CreakingView: BrainMob {
    fn unfrozen(&self) -> bool;

    fn activated(&self) -> bool;
}

pub struct CreakingSwim(Swim);

impl CreakingSwim {
    pub fn new() -> CreakingSwim {
        CreakingSwim(Swim::new(SWIM_CHANCE))
    }
}

impl Default for CreakingSwim {
    fn default() -> CreakingSwim {
        CreakingSwim::new()
    }
}

impl<C: CreakingView> Task<C> for CreakingSwim {
    fn entry_condition(&self) -> &Conditions {
        Task::<C>::entry_condition(&self.0)
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        mob.unfrozen() && self.0.check_extra_start_conditions(mob)
    }

    fn can_still_use(&mut self, mob: &mut C, time: i64) -> bool {
        mob.unfrozen() && self.0.can_still_use(mob, time)
    }

    fn tick(&mut self, mob: &mut C, time: i64) {
        self.0.tick(mob, time);
    }
}

pub fn still_valid<C: BrainView + CombatView>(mob: &C, target: i32) -> bool {
    mob.memories().get(NEAREST_VISIBLE_ATTACKABLE_PLAYERS).is_some_and(|Entities(players)| players.contains(&target))
        && mob.combatant(target).is_some_and(|target| can_attack(mob, &target))
}

pub fn update_activity<C: CreakingView>(mob: &mut C) {
    if mob.unfrozen() {
        mob.mind_mut().set_active_activity_to_first_valid(&ACTIVITY_ORDER);
    } else {
        mob.mind_mut().use_default_activity();
    }
}
