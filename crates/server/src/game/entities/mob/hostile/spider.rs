use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LeapAtTargetGoal, LeaperView, LookAtPlayerGoal, NearestAttackableTargetGoal, Prey,
    RandomLookAroundGoal, RandomStrollGoal, SpiderAttackGoal, SpiderTargetGoal, SpiderView, Threats,
};
use calcite_data::effect_ids::{INVISIBILITY, REGENERATION, SPEED, STRENGTH};
use calcite_data::entity_data_ids::SPIDER_DATA_FLAGS_ID;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::MobState;
use super::super::monster::magic_value_at;
use super::super::view::MobCtx;
use super::super::navigation::Navigation;
use super::super::spawn_gear::Hazard;
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;

pub const SPIDER: &str = "minecraft:spider";
pub const CAVE_SPIDER: &str = "minecraft:cave_spider";
const NARROW_VEHICLE_LIFT: f64 = 0.3125;
const CAVE_NARROW_VEHICLE_LIFT: f64 = 0.21875;
const CLIMBING: u8 = 1;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const LEAP_HEIGHT: f32 = 0.4;
const STROLL_SPEED: f64 = 0.8;
const LOOK_DISTANCE: f32 = 8.0;
const ARMADILLO_AVOID_DISTANCE: f32 = 6.0;
const ARMADILLO_AVOID_WALK_SPEED: f64 = 1.0;
const ARMADILLO_AVOID_SPRINT_SPEED: f64 = 1.2;
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const SPECIAL_EFFECT_CHANCE: f32 = 0.1;
const EFFECT_ROLLS: i32 = 5;
const NORMAL: u8 = 2;
const HARD: u8 = 3;
const NORMAL_POISON_SECONDS: i32 = 7;
const HARD_POISON_SECONDS: i32 = 15;
const TICKS_PER_SECOND: i32 = 20;

pub struct Spider {
    pub cave: bool,
}

impl Spider {
    pub fn narrow_vehicle_lift(&self) -> f64 {
        if self.cave { CAVE_NARROW_VEHICLE_LIFT } else { NARROW_VEHICLE_LIFT }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let name = match voice {
            Voice::Ambient => "minecraft:entity.spider.ambient",
            Voice::Hurt => "minecraft:entity.spider.hurt",
            Voice::Death => "minecraft:entity.spider.death",
            Voice::Step => "minecraft:entity.spider.step",
            Voice::Eat => return None,
        };
        Some(sound_id(name))
    }

    pub fn step_sound(&self) -> StepSound {
        StepSound::Fixed {
            sound: self.voice(Voice::Step).expect("spiders have a step sound").into(),
            volume: STEP_VOLUME,
            pitch: STEP_PITCH,
        }
    }

    pub fn poison_ticks(&self, difficulty: u8) -> Option<i32> {
        if !self.cave {
            return None;
        }
        match difficulty {
            NORMAL => Some(NORMAL_POISON_SECONDS * TICKS_PER_SECOND),
            HARD => Some(HARD_POISON_SECONDS * TICKS_PER_SECOND),
            _ => None,
        }
    }
}

pub fn is_climbing(data: &SynchedData) -> bool {
    data.byte(SPIDER_DATA_FLAGS_ID) & CLIMBING != 0
}

pub fn set_climbing(data: &mut SynchedData, climbing: bool) {
    let flags = data.byte(SPIDER_DATA_FLAGS_ID);
    let flags = if climbing { flags | CLIMBING } else { flags & !CLIMBING };
    data.set(SPIDER_DATA_FLAGS_ID, EntityValue::Byte(flags));
}

pub fn random_effect(random: &mut impl RandomSource) -> usize {
    match random.next_int_bounded(EFFECT_ROLLS) {
        0 | 1 => SPEED,
        2 => STRENGTH,
        3 => REGENERATION,
        _ => INVISIBILITY,
    }
}

pub fn spawn_effect(hazard: &Hazard, random: &mut impl RandomSource) -> Option<usize> {
    (hazard.hard() && random.next_float() < SPECIAL_EFFECT_CHANCE * hazard.special()).then(|| random_effect(random))
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation = Navigation::wall_climber(&mob.living);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::UnscaredArmadillos, ARMADILLO_AVOID_DISTANCE, ARMADILLO_AVOID_WALK_SPEED, ARMADILLO_AVOID_SPRINT_SPEED)));
    goals.add_goal(3, Box::new(LeapAtTargetGoal::new(LEAP_HEIGHT)));
    goals.add_goal(4, Box::new(SpiderAttackGoal::default()));
    goals.add_goal(5, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(2, Box::new(SpiderTargetGoal::new(NearestAttackableTargetGoal::new(Prey::Players, true))));
    targets.add_goal(3, Box::new(SpiderTargetGoal::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true))));
}

impl LeaperView for MobCtx<'_> {
    fn delta_movement(&self) -> [f64; 3] {
        self.me.body.delta
    }

    fn set_delta_movement(&mut self, delta: [f64; 3]) {
        self.me.body.delta = delta;
    }
}

impl SpiderView for MobCtx<'_> {
    fn is_vehicle(&self) -> bool {
        self.carrying
    }

    fn light_magic_value(&self) -> f32 {
        magic_value_at(self.me.world, self.me.level, self.me.body.position, self.me.size.eye_height)
    }
}
