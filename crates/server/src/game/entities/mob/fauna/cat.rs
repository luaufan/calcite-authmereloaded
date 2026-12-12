use calcite_ai::{
    BreedGoal, CatLieOnBlockGoal, CatRelaxOnOwnerGoal, CatSitOnBlockGoal, FloatGoal, FollowOwnerGoal, LeapAtTargetGoal, LookAtPlayerGoal, NonTameRandomTargetGoal,
    OcelotAttackGoal, Prey, RandomStrollGoal, ShyAvoidGoal, ShyTemptGoal, SitWhenOrderedToGoal, TamablePanicGoal, TemptGoal,
};
use calcite_data::attribute_ids::FOLLOW_RANGE;
use calcite_data::entity_data_ids::{CAT_DATA_COLLAR_COLOR, CAT_DATA_SOUND_VARIANT_ID, CAT_DATA_VARIANT_ID, CAT_IS_LYING, CAT_RELAX_STATE_ONE};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::{MobState, mob_mut};
use super::super::ageable::{Animal, in_item_tag};
use super::super::variants::Variants;
use super::super::voice::Voice;
use super::feline::Feline;
use super::pet::{Pet, is_tame, set_tame_flag};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::physics::Dimensions;

pub const CAT: &str = "minecraft:cat";
pub const CLASS_NAME: &str = "Cat";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.3, height: 0.35, eye_height: 0.343_75 };
pub const VARIANTS: Variants = Variants {
    variant: CAT_DATA_VARIANT_ID,
    variant_registry: "minecraft:cat_variant",
    sound: CAT_DATA_SOUND_VARIANT_ID,
    sound_registry: "minecraft:cat_sound_variant",
};
pub const DESPAWN_AGE: i32 = 2400;
const DEFAULT_COLLAR: i32 = 14;
const DYE_COLORS: i32 = 16;
const COLLAR_COLOR: &str = "CollarColor";
const CAT_FOOD: &str = "minecraft:cat_food";
const PURREOW_ODDS: i32 = 4;
const TEMPT_SPEED: f64 = 0.6;
const PANIC_SPEED: f64 = 1.5;
const LIE_SPEED: f64 = 1.1;
const LIE_RANGE: i32 = 8;
const FOLLOW_SPEED: f64 = 1.0;
const FOLLOW_START: f32 = 10.0;
const FOLLOW_STOP: f32 = 5.0;
const SIT_SPEED: f64 = 0.8;
const LEAP_HEIGHT: f32 = 0.3;
const BREED_SPEED: f64 = 0.8;
const STROLL_SPEED: f64 = 0.8;
const STROLL_PROBABILITY: f32 = 1.000_000_1E-5;
const LOOK_DISTANCE: f32 = 10.0;
const AVOID_PRIORITY: i32 = 4;
const AVOID_DISTANCE: f32 = 16.0;
const WALK_SPEED: f64 = 0.8;
const SPRINT_SPEED: f64 = 1.33;
const RABBITS: &[&str] = &["minecraft:rabbit"];
const TURTLES: &[&str] = &["minecraft:turtle"];

#[derive(Default)]
pub struct Cat {
    pub animal: Animal,
    pub pet: Pet,
    pub feline: Feline,
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, CAT_FOOD)
}

fn baby_on_land(target: &calcite_ai::Combatant) -> bool {
    target.baby && !target.in_water
}

pub fn register_goals(mob: &mut MobState) {
    let follow_range = mob.living.attributes.value(FOLLOW_RANGE);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(1, Box::new(TamablePanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(SitWhenOrderedToGoal));
    goals.add_goal(3, Box::new(CatRelaxOnOwnerGoal::default()));
    goals.add_goal(4, Box::new(ShyTemptGoal::cat(TemptGoal::new(TEMPT_SPEED, Box::new(is_food), true))));
    goals.add_goal(5, Box::new(CatLieOnBlockGoal::new(LIE_SPEED, LIE_RANGE)));
    goals.add_goal(6, Box::new(FollowOwnerGoal::new(FOLLOW_SPEED, FOLLOW_START, FOLLOW_STOP)));
    goals.add_goal(7, Box::new(CatSitOnBlockGoal::new(SIT_SPEED)));
    goals.add_goal(8, Box::new(LeapAtTargetGoal::new(LEAP_HEIGHT)));
    goals.add_goal(9, Box::new(OcelotAttackGoal::default()));
    goals.add_goal(10, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(11, Box::new(RandomStrollGoal::water_avoiding_with(STROLL_SPEED, STROLL_PROBABILITY)));
    goals.add_goal(12, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(NonTameRandomTargetGoal::new(Prey::Kinds(RABBITS), false, None, follow_range)));
    targets.add_goal(1, Box::new(NonTameRandomTargetGoal::new(Prey::Kinds(TURTLES), false, Some(baby_on_land), follow_range)));
    reassess_tame_goals(mob, false);
}

pub fn reassess_tame_goals(mob: &mut MobState, tame: bool) {
    let goals = &mut mob.selectors.goals;
    let avoid = goals.take_where(|goal| goal.shy()).unwrap_or_else(|| Box::new(ShyAvoidGoal::cat(AVOID_DISTANCE, WALK_SPEED, SPRINT_SPEED)));
    if !tame {
        goals.add_goal(AVOID_PRIORITY, avoid);
    }
}

pub fn set_tame(entity: &mut Entity, tame: bool) {
    set_tame_flag(&mut entity.data, tame);
    reassess_tame_goals(mob_mut(&mut entity.behavior), tame);
}

pub fn collar_color(data: &SynchedData) -> i32 {
    let color = data.int(CAT_DATA_COLLAR_COLOR);
    if (0..DYE_COLORS).contains(&color) { color } else { 0 }
}

pub fn set_collar_color(data: &mut SynchedData, color: i32) {
    data.set(CAT_DATA_COLLAR_COLOR, EntityValue::Int(color));
}

pub fn lying(data: &SynchedData) -> bool {
    data.boolean(CAT_IS_LYING)
}

pub fn relaxed(data: &SynchedData) -> bool {
    data.boolean(CAT_RELAX_STATE_ONE)
}

pub fn lying_value(lying: bool) -> (u8, EntityValue) {
    (CAT_IS_LYING, EntityValue::Bool(lying))
}

pub fn relaxed_value(relaxed: bool) -> (u8, EntityValue) {
    (CAT_RELAX_STATE_ONE, EntityValue::Bool(relaxed))
}

fn sound(data: &SynchedData, baby: bool, key: &str) -> Option<calcite_data::SoundEvent> {
    let variant = VARIANTS.sound_variant(data)?;
    calcite_data::variant_sound(VARIANTS.sound_registry, variant, baby, key)
}

pub fn eat_sound(data: &SynchedData, baby: bool) -> Option<calcite_data::SoundEvent> {
    sound(data, baby, Voice::Eat.key())
}

pub fn hiss_sound(data: &SynchedData, baby: bool) -> Option<calcite_data::SoundEvent> {
    sound(data, baby, "hiss_sound")
}

pub fn purr_sound(data: &SynchedData, baby: bool) -> Option<calcite_data::SoundEvent> {
    sound(data, baby, "purr_sound")
}

pub fn beg_sound(data: &SynchedData, baby: bool) -> Option<calcite_data::SoundEvent> {
    sound(data, baby, "beg_for_food_sound")
}

pub fn ambient_voice(data: &SynchedData, random: &mut impl RandomSource, baby: bool, in_love: bool) -> Option<calcite_data::SoundEvent> {
    let key = if !is_tame(data) {
        "stray_ambient_sound"
    } else if in_love {
        "purr_sound"
    } else if random.next_int_bounded(PURREOW_ODDS) == 0 {
        "purreow_sound"
    } else {
        Voice::Ambient.key()
    };
    sound(data, baby, key)
}

pub fn voice(data: &SynchedData, baby: bool, voice: Voice) -> Option<calcite_data::SoundEvent> {
    match voice {
        Voice::Hurt | Voice::Death => VARIANTS.voice(data, baby, voice),
        Voice::Ambient | Voice::Eat | Voice::Step => None,
    }
}

impl Cat {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.pet.save(data, put);
        put(COLLAR_COLOR, Tag::Byte(collar_color(data) as i8));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.pet.load(tag, data);
        let collar = tag.byte(COLLAR_COLOR).map_or(DEFAULT_COLLAR, i32::from);
        set_collar_color(data, if (0..DYE_COLORS).contains(&collar) { collar } else { 0 });
    }
}

pub fn is_cat(kind: usize) -> bool {
    calcite_data::entity_types()[kind].name == CAT
}

pub fn sitting_cat(entity: &crate::game::entities::Entity) -> bool {
    !entity.removed && entity.definition().name == CAT && super::pet::in_sitting_pose(&entity.data)
}
