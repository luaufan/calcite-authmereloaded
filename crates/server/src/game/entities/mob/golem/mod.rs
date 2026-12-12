mod copper;
mod copper_brain;
mod copper_interact;
mod copper_life;
mod copper_view;
mod iron;
mod life;
pub(super) mod shulker;
mod shulker_life;
mod shulker_view;
mod snow;
mod view;

use calcite_ai::{
    DefendVillageTargetGoal, GolemRandomStrollInVillageGoal, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, MoveBackToVillageGoal, MoveTowardsTargetGoal,
    NearestAttackableTargetGoal, OfferFlowerGoal, Prey, RandomLookAroundGoal, RandomStrollGoal, RangedAttackGoal, ResetUniversalAngerTargetGoal,
    ShulkerAttackGoal, ShulkerDefenseAttackGoal, ShulkerNearestAttackGoal, ShulkerPeekGoal,
};
use calcite_nbt::{Compound, Tag};

use super::MobState;
use super::fauna::Anger;
use super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
pub use copper::{COPPER_GOLEM, WEATHER_STATES as COPPER_WEATHER_STATES, CopperAct, CopperGolem, container_user as copper_container_user, set_weather_state as set_copper_weather};
pub use copper_brain::{after_brain as copper_after_brain, make_brain as make_copper_brain};
pub use copper_interact::{interact as copper_interact, sheared_by_dispenser as copper_sheared_by_dispenser};
pub use copper_life::{
    become_statue_sound, drop_equipment as copper_drop_equipment, drop_preserved_equipment, hurt as copper_hurt, receive_flower, spawn_sound as copper_spawn_sound, statue_of,
    thunder_hit as copper_thunder_hit, tick_end as copper_tick_end, update_weathering,
};
pub use iron::{IronGolem, iron_golem as is_iron_golem, player_created, repair_with, set_player_created};
pub use life::{ai_step, crack_sound, crackiness_of, holds_breath, hurt_by_water, sprint_particle, target_pushed};
pub use shulker::{MAX_HEAD_ROT as SHULKER_MAX_HEAD_ROT, SHULKER, Shulker, dye as shulker_dye, scale as shulker_scale, set_color as set_shulker_color};
pub use shulker_life::{ShulkerAct, attach_axis as shulker_attach_axis, face_forward, bounding_box as shulker_box, split as split_shulker, collidable as shulker_collidable, hurt as shulker_hurt, is_shulker, settle_position as settle_shulker, started_riding as shulker_started_riding, teleport_somewhere as teleport_shulker, tick_end as shulker_tick_end, tick_start as shulker_tick_start, join_team as shulker_team, travel as shulker_travel};
pub use snow::{mark_sheared, ready_for_shearing, shear_effects, shear_with};
pub use shulker_view::{look_up as shulker_look_up, shulker_ctx};
pub use view::{GolemCtx, Lob, perform_ranged_attack, wants_golem};

pub const IRON_GOLEM: &str = "minecraft:iron_golem";
pub const SNOW_GOLEM: &str = "minecraft:snow_golem";
pub const AMBIENT_INTERVAL: i32 = 120;
const ENEMY: &str = "Enemy";
const IRON_ATTACK_SPEED: f64 = 1.0;
const IRON_TOWARDS_SPEED: f64 = 0.9;
const IRON_TOWARDS_RANGE: f32 = 32.0;
const IRON_VILLAGE_SPEED: f64 = 0.6;
const LOOK_DISTANCE: f32 = 6.0;
const IRON_MOB_INTERVAL: i32 = 5;
const PLAYER_INTERVAL: i32 = 10;
const SNOW_ATTACK_SPEED: f64 = 1.25;
const SNOW_ATTACK_INTERVAL: i32 = 20;
const SNOW_ATTACK_RADIUS: f32 = 10.0;
const SNOW_STROLL_SPEED: f64 = 1.0;
const SNOW_STROLL_PROBABILITY: f32 = 1.000_000_1E-5;
const SNOW_TARGET_INTERVAL: i32 = 10;
const SHULKER_LOOK_DISTANCE: f32 = 8.0;
const SHULKER_LOOK_PROBABILITY: f32 = 0.02;
const SHULKER_CLASS: &[&str] = &["Shulker"];

pub enum Golem {
    Iron(IronGolem),
    Copper(CopperGolem),
    Snow,
    Shulker(Shulker),
}

impl Golem {
    pub fn create(name: &str) -> Option<Golem> {
        match name {
            IRON_GOLEM => Some(Golem::Iron(IronGolem::default())),
            SNOW_GOLEM => Some(Golem::Snow),
            COPPER_GOLEM => Some(Golem::Copper(CopperGolem::default())),
            SHULKER => Some(Golem::Shulker(Shulker::default())),
            _ => None,
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Golem::Iron(_) => "IronGolem",
            Golem::Snow => "SnowGolem",
            Golem::Copper(_) => "CopperGolem",
            Golem::Shulker(_) => "Shulker",
        }
    }

    pub fn anger_mut(&mut self) -> Option<&mut Anger> {
        match self {
            Golem::Iron(iron) => Some(&mut iron.anger),
            Golem::Snow | Golem::Copper(_) | Golem::Shulker(_) => None,
        }
    }

    pub fn voice(&self, data: &SynchedData, voice: Voice) -> Option<u32> {
        let name = match (self, voice) {
            (Golem::Shulker(shulker), voice) => return shulker.voice(data, voice),
            (Golem::Copper(_), voice) => return CopperGolem::voice(data, voice),
            (Golem::Iron(_), Voice::Hurt) => "minecraft:entity.iron_golem.hurt",
            (Golem::Iron(_), Voice::Death) => "minecraft:entity.iron_golem.death",
            (Golem::Iron(_), Voice::Step) => "minecraft:entity.iron_golem.step",
            (Golem::Snow, Voice::Ambient) => "minecraft:entity.snow_golem.ambient",
            (Golem::Snow, Voice::Hurt) => "minecraft:entity.snow_golem.hurt",
            (Golem::Snow, Voice::Death) => "minecraft:entity.snow_golem.death",
            _ => return None,
        };
        Some(sound_id(name))
    }

    pub fn step_sound(&self, data: &SynchedData) -> StepSound {
        match self {
            Golem::Copper(_) => CopperGolem::step_sound(data),
            Golem::Iron(_) => StepSound::Fixed { sound: sound_id("minecraft:entity.iron_golem.step").into(), volume: 1.0, pitch: 1.0 },
            Golem::Snow => StepSound::Block,
            Golem::Shulker(_) => StepSound::Silent,
        }
    }

    pub fn silent_steps(&self) -> bool {
        matches!(self, Golem::Shulker(_))
    }

    pub fn experience(&self) -> i32 {
        match self {
            Golem::Shulker(_) => shulker::EXPERIENCE,
            Golem::Iron(_) | Golem::Snow | Golem::Copper(_) => 0,
        }
    }

    pub fn sensitive_to_water(&self) -> bool {
        matches!(self, Golem::Snow)
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Golem::Iron(iron) => iron.save(data, put),
            Golem::Snow => snow::save(data, put),
            Golem::Copper(copper) => copper.save(data, put),
            Golem::Shulker(shulker) => shulker.save(data, put),
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        match self {
            Golem::Iron(iron) => iron.load(tag, data),
            Golem::Snow => snow::load(tag, data),
            Golem::Copper(copper) => copper.load(tag, data),
            Golem::Shulker(shulker) => shulker.load(tag, data),
        }
    }
}

pub fn walk_target_value(_level: &dyn crate::game::spawning::SpawnView, _block: [i32; 3]) -> f32 {
    0.0
}

pub fn register_goals(mob: &mut MobState) {
    match &mob.kind {
        super::MobKind::Golem(Golem::Iron(_)) => register_iron_goals(mob),
        super::MobKind::Golem(Golem::Snow) => register_snow_goals(mob),
        super::MobKind::Golem(Golem::Shulker(_)) => register_shulker_goals(mob),
        super::MobKind::Golem(Golem::Copper(_)) => copper::constructed(mob),
        _ => {}
    }
}

pub fn constructed_with_random(mob: &mut MobState, random: &mut calcite_random::LegacyRandom) {
    if let super::MobKind::Golem(Golem::Copper(_)) = mob.kind {
        copper::constructed_with_random(mob, random);
    }
}

fn register_iron_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(MeleeAttackGoal::new(IRON_ATTACK_SPEED, true)));
    goals.add_goal(2, Box::new(MoveTowardsTargetGoal::new(IRON_TOWARDS_SPEED, IRON_TOWARDS_RANGE)));
    goals.add_goal(2, Box::new(MoveBackToVillageGoal::new(IRON_VILLAGE_SPEED, false)));
    goals.add_goal(4, Box::new(GolemRandomStrollInVillageGoal::new(IRON_VILLAGE_SPEED)));
    goals.add_goal(5, Box::new(OfferFlowerGoal::default()));
    goals.add_goal(7, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(DefendVillageTargetGoal::default()));
    targets.add_goal(2, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::angry(Prey::Players, PLAYER_INTERVAL, true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::with(Prey::Class(ENEMY), IRON_MOB_INTERVAL, false, None)));
    targets.add_goal(4, Box::new(ResetUniversalAngerTargetGoal::new(false)));
}

fn register_snow_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(RangedAttackGoal::new(SNOW_ATTACK_SPEED, SNOW_ATTACK_INTERVAL, SNOW_ATTACK_RADIUS)));
    goals.add_goal(2, Box::new(RandomStrollGoal::water_avoiding_with(SNOW_STROLL_SPEED, SNOW_STROLL_PROBABILITY)));
    goals.add_goal(3, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(4, Box::new(RandomLookAroundGoal::default()));
    let enemies = NearestAttackableTargetGoal::with(Prey::Class(ENEMY), SNOW_TARGET_INTERVAL, true, None);
    mob.selectors.targets.add_goal(1, Box::new(enemies));
}

fn register_shulker_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(LookAtPlayerGoal::with(SHULKER_LOOK_DISTANCE, SHULKER_LOOK_PROBABILITY, true)));
    goals.add_goal(4, Box::new(ShulkerAttackGoal::default()));
    goals.add_goal(7, Box::new(ShulkerPeekGoal::default()));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(SHULKER_CLASS)));
    targets.add_goal(2, Box::new(ShulkerNearestAttackGoal::default()));
    targets.add_goal(3, Box::new(ShulkerDefenseAttackGoal::default()));
}
