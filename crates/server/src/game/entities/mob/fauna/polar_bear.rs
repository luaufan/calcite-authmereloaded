use calcite_ai::{
    FloatGoal, FollowParentGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, PanicGoal, PolarBearAttackPlayersGoal, PolarBearFoxTargetGoal, PolarBearHurtByTargetGoal,
    Prey, RandomLookAroundGoal, RandomStrollGoal, ResetUniversalAngerTargetGoal,
};
use calcite_data::entity_data_ids::POLAR_BEAR_DATA_STANDING_ID;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::MobState;
use super::super::ageable::Animal;
use super::super::voice::{Voice, sound_id};
use super::anger::Anger;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;

pub const POLAR_BEAR: &str = "minecraft:polar_bear";
pub const CLASS_NAME: &str = "PolarBear";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.7, height: 0.7, eye_height: 0.343_75 };
pub const BABY_CHANCE: f32 = 1.0;
pub const WATER_SLOW_DOWN: f32 = 0.98;
pub const WARNING_TICKS: i32 = 40;
pub const WARNING_SOUND: &str = "minecraft:entity.polar_bear.warning";
const STEP_VOLUME: f32 = 0.15;
const ATTACK_SPEED: f64 = 1.25;
const PANIC_SPEED: f64 = 2.0;
const FOLLOW_SPEED: f64 = 1.25;
const STROLL_SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 6.0;
const ANGER_INTERVAL: i32 = 10;

#[derive(Default)]
pub struct PolarBear {
    pub animal: Animal,
    pub anger: Anger,
    pub warning_ticks: i32,
}

impl PolarBear {
    pub fn tick_warning(&mut self) {
        if self.warning_ticks > 0 {
            self.warning_ticks -= 1;
        }
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        self.anger.save_kept(put);
    }

    pub fn load(&mut self, tag: &Compound) {
        self.anger.load_kept(tag);
    }
}

pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(1, Box::new(MeleeAttackGoal::new(ATTACK_SPEED, true).rearing()));
    goals.add_goal(1, Box::new(PanicGoal::new(PANIC_SPEED)));
    goals.add_goal(4, Box::new(FollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(5, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(7, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(PolarBearHurtByTargetGoal::default()));
    targets.add_goal(2, Box::new(PolarBearAttackPlayersGoal::default()));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::angry(Prey::Players, ANGER_INTERVAL, true)));
    targets.add_goal(4, Box::new(PolarBearFoxTargetGoal::default()));
    targets.add_goal(5, Box::new(ResetUniversalAngerTargetGoal::new(false)));
}

pub fn standing_value(standing: bool) -> (u8, EntityValue) {
    (POLAR_BEAR_DATA_STANDING_ID, EntityValue::Bool(standing))
}

pub fn voice(baby: bool, voice: Voice) -> Option<u32> {
    match voice {
        Voice::Ambient if baby => Some(sound_id("minecraft:entity.polar_bear.ambient_baby")),
        Voice::Ambient => Some(sound_id("minecraft:entity.polar_bear.ambient")),
        Voice::Hurt => Some(sound_id("minecraft:entity.polar_bear.hurt")),
        Voice::Death => Some(sound_id("minecraft:entity.polar_bear.death")),
        Voice::Step => Some(sound_id("minecraft:entity.polar_bear.step")),
        Voice::Eat => None,
    }
}

pub fn step_sound() -> StepSound {
    voice(false, Voice::Step).map_or(StepSound::Block, |sound| StepSound::Fixed { sound: sound.into(), volume: STEP_VOLUME, pitch: 1.0 })
}
