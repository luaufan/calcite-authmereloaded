use calcite_ai::{
    BegGoal, BreedGoal, FloatGoal, FollowOwnerGoal, HurtByTargetGoal, LeapAtTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal,
    NonTameRandomTargetGoal, OwnerTargetGoal, Prey, RandomLookAroundGoal, RandomStrollGoal, ResetUniversalAngerTargetGoal, SitWhenOrderedToGoal,
    TamablePanicGoal, WolfAvoidEntityGoal,
};
use calcite_data::attribute_ids::{FOLLOW_RANGE, MAX_HEALTH};
use calcite_data::entity_data_ids::{WOLF_DATA_ANGER_END_TIME, WOLF_DATA_COLLAR_COLOR, WOLF_DATA_INTERESTED_ID, WOLF_DATA_SOUND_VARIANT_ID, WOLF_DATA_VARIANT_ID};
use calcite_data::registry;
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::MobState;
use super::super::ageable::{Animal, in_item_tag};
use super::super::living::{Living, health, set_health};
use super::super::variants::Variants;
use super::super::voice::{Voice, sound_id};
use super::anger::{Anger, end_time, is_angry};
use super::pet::{Pet, is_tame, set_tame_flag};
use super::shake::Shake;
use crate::game::entities::data::SynchedData;
use crate::physics::Dimensions;

pub const WOLF: &str = "minecraft:wolf";
pub const CLASS_NAME: &str = "Wolf";
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 0.3,
    height: 0.425,
    eye_height: 0.343_75,
};
pub const VARIANTS: Variants = Variants {
    variant: WOLF_DATA_VARIANT_ID,
    variant_registry: "minecraft:wolf_variant",
    sound: WOLF_DATA_SOUND_VARIANT_ID,
    sound_registry: "minecraft:wolf_sound_variant",
};
pub const ANGER_SLOT: u8 = WOLF_DATA_ANGER_END_TIME;
pub const SOUND_VOLUME: f32 = 0.4;
pub const SITTING_HEAD_X_ROT: i32 = 20;
pub const MAX_CLUSTER_SIZE: i32 = 8;
pub const DEFAULT_COLLAR: i32 = 14;
const COLLAR_COLOR: &str = "CollarColor";
const DYE_COLORS: i32 = 16;
const WOLF_FOOD: &str = "minecraft:wolf_food";
const BONE: &str = "minecraft:bone";
const ITEM_REGISTRY: &str = "minecraft:item";
const START_HEALTH: f64 = 8.0;
const TAME_HEALTH: f32 = 40.0;
const WHINE_HEALTH: f32 = 20.0;
const PANT_ODDS: i32 = 3;
const ARMOR_DAMAGE_SOUND: &str = "minecraft:item.wolf_armor.damage";
const PANIC_SPEED: f64 = 1.5;
const AVOID_DISTANCE: f32 = 24.0;
const AVOID_SPEED: f64 = 1.5;
const LEAP_HEIGHT: f32 = 0.4;
const ATTACK_SPEED: f64 = 1.0;
const FOLLOW_SPEED: f64 = 1.0;
const FOLLOW_START: f32 = 10.0;
const FOLLOW_STOP: f32 = 2.0;
const BREED_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 1.0;
const BEG_DISTANCE: f32 = 8.0;
const LOOK_DISTANCE: f32 = 8.0;
const ANGER_INTERVAL: i32 = 10;
const PREY: &[&str] = &["minecraft:sheep", "minecraft:rabbit", "minecraft:fox"];
const TURTLES: &[&str] = &["minecraft:turtle"];
const SKELETONS: &[&str] = &["minecraft:skeleton", "minecraft:stray", "minecraft:wither_skeleton", "minecraft:bogged", "minecraft:parched"];

#[derive(Default)]
pub struct Wolf {
    pub animal: Animal,
    pub pet: Pet,
    pub anger: Anger,
    pub shake: Shake,
}

fn item_id(name: &str) -> Option<u32> {
    registry(ITEM_REGISTRY)?.id_of(name).map(|id| id as u32)
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, WOLF_FOOD)
}

pub fn is_bone(item: u32) -> bool {
    item_id(BONE) == Some(item)
}

fn baby_on_land(target: &calcite_ai::Combatant) -> bool {
    target.baby && !target.in_water
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation.malus.set(PathType::PowderSnow, -1.0);
    mob.navigation.malus.set(PathType::OnTopOfPowderSnow, -1.0);
    let follow_range = mob.living.attributes.value(FOLLOW_RANGE);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(1, Box::new(TamablePanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(SitWhenOrderedToGoal));
    goals.add_goal(3, Box::new(WolfAvoidEntityGoal::new(AVOID_DISTANCE, AVOID_SPEED, AVOID_SPEED)));
    goals.add_goal(4, Box::new(LeapAtTargetGoal::new(LEAP_HEIGHT)));
    goals.add_goal(5, Box::new(MeleeAttackGoal::new(ATTACK_SPEED, true)));
    goals.add_goal(6, Box::new(FollowOwnerGoal::new(FOLLOW_SPEED, FOLLOW_START, FOLLOW_STOP)));
    goals.add_goal(7, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(8, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(9, Box::new(BegGoal::new(BEG_DISTANCE)));
    goals.add_goal(10, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(10, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(OwnerTargetGoal::hurt_by()));
    targets.add_goal(2, Box::new(OwnerTargetGoal::hurt()));
    targets.add_goal(3, Box::new(HurtByTargetGoal::alerting_others(&[])));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::angry(Prey::Players, ANGER_INTERVAL, true)));
    targets.add_goal(5, Box::new(NonTameRandomTargetGoal::new(Prey::Kinds(PREY), false, None, follow_range)));
    targets.add_goal(6, Box::new(NonTameRandomTargetGoal::new(Prey::Kinds(TURTLES), false, Some(baby_on_land), follow_range)));
    targets.add_goal(7, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(SKELETONS), false)));
    targets.add_goal(8, Box::new(ResetUniversalAngerTargetGoal::new(true)));
}

pub fn collar_color(data: &SynchedData) -> i32 {
    let color = data.int(WOLF_DATA_COLLAR_COLOR);
    if (0..DYE_COLORS).contains(&color) { color } else { 0 }
}

pub fn set_collar_color(data: &mut SynchedData, color: i32) {
    data.set(WOLF_DATA_COLLAR_COLOR, EntityValue::Int(color));
}

pub fn interested_value(interested: bool) -> (u8, EntityValue) {
    (WOLF_DATA_INTERESTED_ID, EntityValue::Bool(interested))
}

pub fn apply_taming_side_effects(data: &mut SynchedData, living: &mut Living) {
    if is_tame(data) {
        living.attributes.set_base(MAX_HEALTH, f64::from(TAME_HEALTH));
        set_health(data, living, TAME_HEALTH);
    } else {
        living.attributes.set_base(MAX_HEALTH, START_HEALTH);
    }
}

pub fn set_tame(data: &mut SynchedData, living: &mut Living, tame: bool) {
    set_tame_flag(data, tame);
    apply_taming_side_effects(data, living);
}

pub fn angry(data: &SynchedData, game_time: i64) -> bool {
    is_angry(end_time(data, ANGER_SLOT), game_time)
}

pub fn ambient_voice(data: &SynchedData, random: &mut impl RandomSource, baby: bool, game_time: i64) -> Option<calcite_data::SoundEvent> {
    let key = if angry(data, game_time) {
        "growl_sound"
    } else if random.next_int_bounded(PANT_ODDS) == 0 {
        if is_tame(data) && health(data) < WHINE_HEALTH { "whine_sound" } else { "pant_sound" }
    } else {
        Voice::Ambient.key()
    };
    let variant = VARIANTS.sound_variant(data)?;
    calcite_data::variant_sound(VARIANTS.sound_registry, variant, baby, key)
}

pub fn voice(data: &SynchedData, baby: bool, voice: Voice) -> Option<calcite_data::SoundEvent> {
    match voice {
        Voice::Eat => None,
        _ => VARIANTS.voice(data, baby, voice),
    }
}

pub fn armor_damage_sound() -> u32 {
    sound_id(ARMOR_DAMAGE_SOUND)
}

impl Wolf {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.pet.save(data, put);
        put(COLLAR_COLOR, Tag::Byte(collar_color(data) as i8));
        self.anger.save(data, ANGER_SLOT, put);
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, living: &mut Living) {
        if !self.pet.load(tag, data) {
            apply_taming_side_effects(data, living);
        }
        let collar = tag.byte(COLLAR_COLOR).map_or(DEFAULT_COLLAR, i32::from);
        set_collar_color(data, if (0..DYE_COLORS).contains(&collar) { collar } else { 0 });
        self.anger.load(tag, data, ANGER_SLOT);
    }
}
