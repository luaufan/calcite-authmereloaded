use calcite_math::JavaFloat;
use calcite_ai::brain::behaviors::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, CountDownCooldownTicks, FollowTemptation, LongJumpMidJump, LongJumpToRandomPos, LookAtTargetSink, Lookable,
    MID_JUMP_TIME_OUT, MoveToTargetSink, PREPARE_RAM_TIME_OUT, PrepareRamNearestTarget, RANDOM_JUMP_TIME_OUT, RandomStroll, SetEntityLookTargetSometimes,
    SetWalkTargetFromLookTarget, Swim,
};
use calcite_ai::brain::keys::{LONG_JUMP_COOLDOWN_TICKS, RAM_COOLDOWN_TICKS, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::mobs::goat::{
    ADULT_FOLLOW_RANGE, IDLE_REQUIREMENTS, LONG_JUMP_REQUIREMENTS, MAX_JUMP_VELOCITY_MULTIPLIER, MAX_LONG_JUMP_HEIGHT, MAX_LONG_JUMP_WIDTH,
    PREPARING_TO_RAM_SPEED, RAM_DISTANCES, RAM_PREPARE_TIME, RAM_REQUIREMENTS, RAM_TIME_OUT, RamTarget, TIME_BETWEEN_LONG_JUMPS, ram_cooldown_on_fail,
};
use calcite_ai::brain::sensors::{AdultSensor, HurtBySensor, NearestItemSensor, NearestLivingEntitySensor, PlayerSensor, TemptingSensor};
use calcite_ai::brain::mobs::goat as goat_ai;
use calcite_ai::brain::{Activity, ActivityData, Brain, DoNothing, Fixed, GateBehavior, OneShot, PackedMemory, Timed};
use calcite_data::attribute_ids::ATTACK_DAMAGE;
use calcite_data::entity_data_ids::{GOAT_DATA_HAS_LEFT_HORN, GOAT_DATA_HAS_RIGHT_HORN, GOAT_DATA_IS_SCREAMING_GOAT};
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::{Animal, in_item_tag};
use super::interact::stack_of;
use super::thinker::Thinker;
use super::brain_build::{timed, type_id};
use super::view::MobCtx;
use super::voice::{Voice, sound_id};
use super::{MobBehavior, MobKind, MobSensor as BoxedSensor, MobState, mob_mut};
use calcite_pathfinding::PathType;
use crate::game::entities::entity::Entity;
use crate::game::entities::data::SynchedData;
use crate::game::play::attributes::Attributes;
use crate::game::entities::tick::Effect;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;

pub const GOAT: &str = "minecraft:goat";
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 0.45,
    height: 0.65,
    eye_height: 0.59375,
};
pub const MAX_HEAD_Y_ROT: i32 = 15;
pub const FALL_DAMAGE_REDUCTION: i32 = 10;
pub const LONG_JUMPING_POSE: i32 = 6;
pub const LONG_JUMPING_SCALE: f32 = 0.7;
const SCREAMING_CHANCE: f64 = 0.02;
const BLOCKED_MALUS: f32 = -1.0;
const UNIHORN_CHANCE: f32 = 0.1;
const ADULT_ATTACK_DAMAGE: f64 = 2.0;
const BABY_ATTACK_DAMAGE: f64 = 1.0;
const FOOD: &str = "minecraft:goat_food";
const GOAT_HORN: &str = "minecraft:goat_horn";
const INSTRUMENT: &str = "minecraft:instrument";
const INSTRUMENT_REGISTRY: &str = "minecraft:instrument";
const REGULAR_HORNS: &str = "minecraft:regular_goat_horns";
const SCREAMING_HORNS: &str = "minecraft:screaming_goat_horns";
const PLAYER: &str = "minecraft:player";
const STEP_SOUND: &str = "minecraft:entity.goat.step";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const SWIM_CHANCE: f32 = 0.8;
const PANIC_SPEED: f32 = 2.0;
const PANIC_DURATION: (i32, i32) = (100, 120);
const LOOK_DURATION: (i32, i32) = (45, 90);
const WALK_DURATION: (i32, i32) = (150, 250);
const LOVE_DURATION: i32 = 110;
const PLAYER_LOOK_DISTANCE: f32 = 6.0;
const PLAYER_LOOK_INTERVAL: (i32, i32) = (30, 60);
const TEMPTED_SPEED: f32 = 1.25;
const FOLLOWING_ADULT_SPEED: f32 = 1.25;
const IDLE_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE_DURATION: (i32, i32) = (30, 60);

#[derive(Default)]
pub struct Goat {
    pub animal: Animal,
    pub baby_damage: bool,
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    mob.navigation.malus.set(PathType::PowderSnow, BLOCKED_MALUS);
    mob.navigation.malus.set(PathType::OnTopOfPowderSnow, BLOCKED_MALUS);
}

pub fn clamped_head(body: f32, head: f32) -> f32 {
    let limit = MAX_HEAD_Y_ROT as f32;
    body + calcite_java::mth::wrap_degrees(head - body).java_clamp(-limit, limit)
}

pub fn screaming(data: &SynchedData) -> bool {
    data.boolean(GOAT_DATA_IS_SCREAMING_GOAT)
}

pub fn set_screaming(data: &mut SynchedData, screaming: bool) {
    data.set(GOAT_DATA_IS_SCREAMING_GOAT, EntityValue::Bool(screaming));
}

pub fn horns(data: &SynchedData) -> (bool, bool) {
    (data.boolean(GOAT_DATA_HAS_LEFT_HORN), data.boolean(GOAT_DATA_HAS_RIGHT_HORN))
}

pub fn remove_horn(data: &mut SynchedData, left: bool) {
    data.set(horn_slot(left), EntityValue::Bool(false));
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn dimensions(adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
    posed(adult, baby, data.pose())
}

pub fn posed(adult: Dimensions, baby: bool, pose: i32) -> Dimensions {
    if pose == LONG_JUMPING_POSE {
        return long_jumping(adult, baby);
    }
    if baby { BABY_DIMENSIONS } else { adult }
}

pub fn long_jumping(adult: Dimensions, baby: bool) -> Dimensions {
    let size = if baby { BABY_DIMENSIONS } else { adult };
    Dimensions {
        width: size.width * LONG_JUMPING_SCALE,
        height: size.height * LONG_JUMPING_SCALE,
        eye_height: size.eye_height * LONG_JUMPING_SCALE,
    }
}

pub fn horn_slot(left: bool) -> u8 {
    if left { GOAT_DATA_HAS_LEFT_HORN } else { GOAT_DATA_HAS_RIGHT_HORN }
}

fn java_uuid_hash(uuid: u128) -> i32 {
    let hilo = ((uuid >> 64) as i64) ^ (uuid as i64);
    ((hilo >> 32) as i32) ^ (hilo as i32)
}

pub fn create_horn(uuid: u128, screaming: bool) -> ItemStack {
    let mut random = LegacyRandom::new(i64::from(java_uuid_hash(uuid)));
    let tag = if screaming { SCREAMING_HORNS } else { REGULAR_HORNS };
    let mut horn = stack_of(GOAT_HORN);
    let tags = calcite_data::tags();
    let horns = tags.get(INSTRUMENT_REGISTRY, tag).filter(|horns| !horns.is_empty());
    if let Some(horns) = horns {
        let size = i32::try_from(horns.len()).expect("a horn tag is small");
        let instrument = horns[random.next_int_bounded(size) as usize];
        horn.set_component(INSTRUMENT, Value::Reference(instrument));
    }
    horn
}

impl Goat {
    pub fn age_boundary_reached(&mut self, attributes: &mut Attributes, baby: bool) {
        self.baby_damage = baby;
        attributes.set_base(ATTACK_DAMAGE, if baby { BABY_ATTACK_DAMAGE } else { ADULT_ATTACK_DAMAGE });
    }

    pub fn follow_age(&mut self, attributes: &mut Attributes) {
        let baby = self.animal.ageable.age < 0;
        if baby != self.baby_damage {
            self.age_boundary_reached(attributes, baby);
        }
    }

    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        let (left, right) = horns(data);
        put("IsScreamingGoat", Tag::Byte(i8::from(screaming(data))));
        put("HasLeftHorn", Tag::Byte(i8::from(left)));
        put("HasRightHorn", Tag::Byte(i8::from(right)));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        set_screaming(data, tag.boolean("IsScreamingGoat").unwrap_or(false));
        data.set(GOAT_DATA_HAS_LEFT_HORN, EntityValue::Bool(tag.boolean("HasLeftHorn").unwrap_or(true)));
        data.set(GOAT_DATA_HAS_RIGHT_HORN, EntityValue::Bool(tag.boolean("HasRightHorn").unwrap_or(true)));
        if self.animal.ageable.age < 0 {
            self.age_boundary_reached(attributes, true);
        }
    }
}

fn init_memories(entity: &mut Entity, random: &mut impl RandomSource) {
    if let Some(thinker) = mob_mut(&mut entity.behavior).thinker.as_deref_mut() {
        goat_ai::init_memories(&mut thinker.mind.memories, random);
    }
}

fn goat_of(entity: &mut Entity) -> (&mut Goat, &mut Attributes, &mut SynchedData) {
    let Entity { behavior, data, .. } = entity;
    let mob = mob_mut(behavior);
    let MobKind::Goat(goat) = &mut mob.kind else {
        unreachable!("only goats are goats");
    };
    (goat, &mut mob.living.attributes, data)
}

pub fn finalize_spawn(entity: &mut Entity, random: &mut impl RandomSource) {
    init_memories(entity, random);
    let (goat, attributes, data) = goat_of(entity);
    set_screaming(data, random.next_double() < SCREAMING_CHANCE);
    let baby = goat.animal.ageable.age < 0;
    goat.age_boundary_reached(attributes, baby);
    if !baby && random.next_float() < UNIHORN_CHANCE {
        let left = random.next_boolean();
        remove_horn(data, left);
    }
}

pub fn follow_age(entity: &mut Entity) {
    let (goat, attributes, _) = goat_of(entity);
    goat.follow_age(attributes);
}

pub fn pass_on(child: &mut Entity, (mother, father): (&SynchedData, &SynchedData), random: &mut impl RandomSource) {
    init_memories(child, random);
    let parent = if random.next_boolean() { mother } else { father };
    let screams = screaming(parent) || random.next_double() < SCREAMING_CHANCE;
    set_screaming(&mut child.data, screams);
    follow_age(child);
}

pub fn voice(data: &SynchedData, voice: Voice) -> Option<u32> {
    let screams = screaming(data);
    let name = match voice {
        Voice::Ambient if screams => "minecraft:entity.goat.screaming.ambient",
        Voice::Ambient => "minecraft:entity.goat.ambient",
        Voice::Hurt if screams => "minecraft:entity.goat.screaming.hurt",
        Voice::Hurt => "minecraft:entity.goat.hurt",
        Voice::Death if screams => "minecraft:entity.goat.screaming.death",
        Voice::Death => "minecraft:entity.goat.death",
        Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn eat_sound(data: &SynchedData) -> u32 {
    sound_id(if screaming(data) { "minecraft:entity.goat.screaming.eat" } else { "minecraft:entity.goat.eat" })
}

pub fn eating_sounds(entity: &Entity) -> [Effect; 2] {
    super::interact::level_pitched_eating(entity, eat_sound(&entity.data))
}

pub fn milk_sound(data: &SynchedData) -> &'static str {
    if screaming(data) { "minecraft:entity.goat.screaming.milk" } else { "minecraft:entity.goat.milk" }
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}


fn core() -> ActivityData<MobBehavior> {
    let default = (Timed::<()>::DEFAULT_DURATION, Timed::<()>::DEFAULT_DURATION);
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(Swim::new(SWIM_CHANCE), default),
        timed(AnimalPanic::new(PANIC_SPEED), PANIC_DURATION),
        timed(LookAtTargetSink, LOOK_DURATION),
        timed(MoveToTargetSink::default(), WALK_DURATION),
        timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS), default),
        timed(CountDownCooldownTicks::new(LONG_JUMP_COOLDOWN_TICKS), default),
        timed(CountDownCooldownTicks::new(RAM_COOLDOWN_TICKS), default),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let default = (Timed::<()>::DEFAULT_DURATION, Timed::<()>::DEFAULT_DURATION);
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 2),
        (Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH))), 2),
        (Box::new(DoNothing::new(IDLE_DURATION.0, IDLE_DURATION.1)), 1),
    ];
    let player = Lookable::Kind(type_id(PLAYER));
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, Box::new(OneShot::new(SetEntityLookTargetSometimes::new(player, PLAYER_LOOK_DISTANCE, PLAYER_LOOK_INTERVAL)))),
        (0, timed(AnimalMakeLove::new(type_id(GOAT)), (LOVE_DURATION, LOVE_DURATION))),
        (1, timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)), default)),
        (2, Box::new(OneShot::new(BabyFollowAdult::new(ADULT_FOLLOW_RANGE, Fixed(FOLLOWING_ADULT_SPEED))))),
        (3, Box::new(GateBehavior::run_one(&[], strolling))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

fn long_jump() -> ActivityData<MobBehavior> {
    let to_random = LongJumpToRandomPos::new(TIME_BETWEEN_LONG_JUMPS, MAX_LONG_JUMP_HEIGHT, MAX_LONG_JUMP_WIDTH, MAX_JUMP_VELOCITY_MULTIPLIER);
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(LongJumpMidJump::new(TIME_BETWEEN_LONG_JUMPS), (MID_JUMP_TIME_OUT, MID_JUMP_TIME_OUT))),
        (1, timed(to_random, (RANDOM_JUMP_TIME_OUT, RANDOM_JUMP_TIME_OUT))),
    ];
    ActivityData::prioritized(Activity::LongJump, behaviors).requiring(&LONG_JUMP_REQUIREMENTS)
}

fn cooldown_on_fail(mob: &MobCtx) -> i32 {
    ram_cooldown_on_fail(mob)
}

fn ram_targetable(mob: &mut MobCtx, target: i32) -> bool {
    mob.goat_ram_targetable(target)
}

fn ram() -> ActivityData<MobBehavior> {
    let prepare = PrepareRamNearestTarget::new(cooldown_on_fail, RAM_DISTANCES, PREPARING_TO_RAM_SPEED, ram_targetable, RAM_PREPARE_TIME);
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(RamTarget::default(), (RAM_TIME_OUT, RAM_TIME_OUT))),
        (1, timed(prepare, (PREPARE_RAM_TIME_OUT, PREPARE_RAM_TIME_OUT))),
    ];
    ActivityData::prioritized(Activity::Ram, behaviors).requiring(&RAM_REQUIREMENTS)
}


pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![
        Box::new(NearestLivingEntitySensor),
        Box::new(PlayerSensor),
        Box::new(NearestItemSensor),
        Box::new(AdultSensor),
        Box::new(HurtBySensor),
        Box::new(TemptingSensor),
    ];
    let activities = vec![core(), idle(), long_jump(), ram()];
    let (brain, mind) = Brain::build::<MobCtx<'_>>(sensors, activities, packed, random);
    Thinker { mind, brain }
}
