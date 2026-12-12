use calcite_ai::brain::behaviors::{
    AnimalMakeLove, AnimalPanic, CountDownCooldownTicks, FollowTemptation, LongJumpMidJump, LongJumpToRandomPos, LookAtTargetSink, Lookable, MID_JUMP_TIME_OUT,
    MoveToTargetSink, RANDOM_JUMP_TIME_OUT, RandomStroll, SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, StartAttacking, StopAttackingIfTargetInvalid,
    SwimStroll, TriggerIf, TryFindLand, TryFindLandNearLiquid, TryLaySpawnOnFluidNearLand,
};
use calcite_ai::brain::keys::{LONG_JUMP_COOLDOWN_TICKS, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::mobs::frog::{
    CROAK_TIME_OUT, Croak, FROG_TRIES_TO_FIND_LAND_NEAR, FrogAttackablesSensor, FrogLanding, IDLE_REQUIREMENTS, IDLE_SPEED, IN_WATER_SPEED, LAY_SPAWN_REQUIREMENTS,
    LONG_JUMP_REQUIREMENTS, MAX_JUMP_VELOCITY_MULTIPLIER, MAX_LONG_JUMP_HEIGHT, MAX_LONG_JUMP_WIDTH, PANIC_SPEED, PREFERRED_BLOCKS_CHANCE, SWIM_REQUIREMENTS,
    ShootTongue, TEMPTED_SPEED, TIME_BETWEEN_LONG_JUMPS, TONGUE_ERASED, TONGUE_REQUIREMENTS, TONGUE_TIME_OUT, can_attack, nearest_attackable,
};
use calcite_ai::brain::mobs::frog as frog_ai;
use calcite_ai::brain::sensors::{HurtBySensor, NearestLivingEntitySensor, TemptingSensor};
use calcite_ai::brain::village_sensors::IsInWaterSensor;
use calcite_ai::brain::{Activity, ActivityData, Brain, Fixed, GateBehavior, MemoryKind, MemoryStatus, Memories, OneShot, OrderPolicy, PackedMemory, RunningPolicy};
use calcite_ai::{MoveStyle, SmoothSwimming};
use calcite_data::data_serializers::OPTIONAL_UNSIGNED_INT;
use calcite_data::entity_data_ids::{FROG_DATA_TONGUE_TARGET_ID, FROG_DATA_VARIANT_ID};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::{Animal, in_item_tag};
use super::navigation::Navigation;
use super::spawn::{SpawnContext, select_variant};
use super::thinker::Thinker;
use super::variants::{key_in, set_key_in};
use super::brain_build::{timed, default_timed, type_id};
use super::view::MobCtx;
use super::voice::{Voice, sound_id};
use super::{MobBehavior, MobKind, MobSensor as BoxedSensor, MobState, mob_mut};
use crate::game::entities::data::SynchedData;
use crate::game::entities::effect::Heard;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Physique, Place, StepSound};
use crate::game::sounds::NEUTRAL;

pub const FROG: &str = "minecraft:frog";
pub const FALL_DAMAGE_REDUCTION: i32 = 5;
pub const HEAD_ROT_SPEED: i32 = 35;
pub const MAX_HEAD_Y_ROT: i32 = 5;
const VARIANT: &str = "variant";
const VARIANT_REGISTRY: &str = "minecraft:frog_variant";
const FOOD: &str = "minecraft:frog_food";
const PLAYER: &str = "minecraft:player";
const STEP_SOUND: &str = "minecraft:entity.frog.step";
const EAT_SOUND: &str = "minecraft:entity.frog.eat";
const STEP_VOLUME: f32 = 0.15;
const LOUD: f32 = 2.0;
const PITCH: f32 = 1.0;
const WATER_MALUS: f32 = 4.0;
const DROP_DOWN_MALUS: f32 = -1.0;
const WATER_DRAG: f64 = 0.9;
const LOOK_DURATION: (i32, i32) = (45, 90);
const WALK_DURATION: (i32, i32) = (150, 250);
const PANIC_DURATION: (i32, i32) = (100, 120);
const LOVE_DURATION: i32 = 110;
const PLAYER_LOOK_DISTANCE: f32 = 6.0;
const PLAYER_LOOK_INTERVAL: (i32, i32) = (30, 60);
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const LAND_RANGE: i32 = 6;
const SWIM_LAND_RANGE: i32 = 8;
const SWIM_LAND_SPEED: f32 = 1.5;
const LAY_LAND_RANGE: i32 = 8;
const NO_TONGUE: i32 = 0;
const WALK_ABSENT: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::WalkTarget, MemoryStatus::ValueAbsent)];
const SMOOTH_SWIMMING: SmoothSwimming =
    SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water_speed_modifier: 0.02, outside_water_speed_modifier: 0.1, apply_gravity: true };

#[derive(Default)]
pub struct Frog {
    pub animal: Animal,
}

impl Frog {
    pub fn new() -> Frog {
        let mut frog = Frog::default();
        frog.animal.ageable.never_baby = true;
        frog
    }

    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(variant) = key_in(data, FROG_DATA_VARIANT_ID, VARIANT_REGISTRY) {
            put(VARIANT, Tag::String(variant.to_owned()));
        }
    }

    pub fn load(tag: &Compound, data: &mut SynchedData) {
        if let Some(variant) = tag.string(VARIANT) {
            set_key_in(data, FROG_DATA_VARIANT_ID, VARIANT_REGISTRY, variant);
        }
    }
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Frog, &mob.living);
    mob.navigation.malus.set(PathType::Water, WATER_MALUS);
    mob.navigation.malus.set(PathType::DropDown, DROP_DOWN_MALUS);
    mob.controls.movement.style = MoveStyle::SmoothSwimming(SMOOTH_SWIMMING);
}

pub fn is_frog(entity: &Entity) -> bool {
    super::state(entity).is_some_and(|mob| matches!(mob.kind, MobKind::Frog(_)))
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn variant(data: &SynchedData) -> Option<&'static str> {
    key_in(data, FROG_DATA_VARIANT_ID, VARIANT_REGISTRY)
}

pub fn set_variant_id(data: &mut SynchedData, id: u32) {
    if let EntityValue::Id(serializer, _) = *data.get(FROG_DATA_VARIANT_ID) {
        data.set(FROG_DATA_VARIANT_ID, EntityValue::Id(serializer, id as i32));
    }
}

pub fn tongue_target(data: &SynchedData) -> Option<i32> {
    match *data.get(FROG_DATA_TONGUE_TARGET_ID) {
        EntityValue::Id(_, id) if id != NO_TONGUE => Some(id - 1),
        _ => None,
    }
}

pub fn tongue_value(target: Option<i32>) -> EntityValue {
    EntityValue::Id(i32::from(OPTIONAL_UNSIGNED_INT), target.map_or(NO_TONGUE, |id| id + 1))
}

pub fn finalize_spawn(entity: &mut Entity, context: &SpawnContext, random: &mut impl RandomSource) {
    if let Some(variant) = select_variant(VARIANT_REGISTRY, context, random) {
        set_key_in(&mut entity.data, FROG_DATA_VARIANT_ID, VARIANT_REGISTRY, variant);
    }
    if let Some(thinker) = mob_mut(&mut entity.behavior).thinker.as_deref_mut() {
        frog_ai::init_memories(&mut thinker.mind.memories, random);
    }
}

pub fn bred_offspring(random: &mut impl RandomSource) {
    frog_ai::init_memories(&mut Memories::default(), random);
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => "minecraft:entity.frog.ambient",
        Voice::Hurt => "minecraft:entity.frog.hurt",
        Voice::Death => "minecraft:entity.frog.death",
        Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch: PITCH }
}

pub fn eating_sound(entity: &Entity) -> Effect {
    let sound = Footstep { sound: sound_id(EAT_SOUND).into(), volume: LOUD, pitch: PITCH, position: entity.body.position };
    Effect::Heard(Heard { sound, source: NEUTRAL, entity: true, except: None })
}

pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, (input, speed): ([f32; 3], f32)) -> bool {
    if !(is_frog(entity) || super::axolotl::is_axolotl(entity) || super::nautilus::is_nautilus(entity)) || !entity.in_water() {
        return false;
    }
    let body = &mut entity.body;
    body.move_relative(speed, input);
    let delta = body.delta;
    body.move_by(place, physique, delta);
    body.delta = body.delta.map(|axis| axis * WATER_DRAG);
    super::swimming::float_while_ridden(entity);
    true
}




fn on_ground(mob: &MobCtx) -> bool {
    mob.me.body.on_ground
}

fn in_water(mob: &MobCtx) -> bool {
    mob.me.in_water
}

fn attack_allowed(mob: &MobCtx) -> bool {
    can_attack(mob)
}

fn attackable(mob: &mut MobCtx) -> Option<i32> {
    nearest_attackable(mob)
}

fn look_at_players() -> Box<MobBehavior> {
    Box::new(OneShot::new(SetEntityLookTargetSometimes::new(Lookable::Kind(type_id(PLAYER)), PLAYER_LOOK_DISTANCE, PLAYER_LOOK_INTERVAL)))
}

fn start_attacking() -> Box<MobBehavior> {
    Box::new(OneShot::new(StartAttacking::when(attack_allowed, attackable)))
}

fn look_walk() -> Box<MobBehavior> {
    Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH)))
}

fn croak() -> Box<MobBehavior> {
    timed(Croak::default(), (CROAK_TIME_OUT, CROAK_TIME_OUT))
}

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(AnimalPanic::new(PANIC_SPEED), PANIC_DURATION),
        timed(LookAtTargetSink, LOOK_DURATION),
        timed(MoveToTargetSink::default(), WALK_DURATION),
        default_timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS)),
        default_timed(CountDownCooldownTicks::new(LONG_JUMP_COOLDOWN_TICKS)),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let choices: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 1),
        (look_walk(), 1),
        (croak(), 3),
        (Box::new(OneShot::new(TriggerIf::new(on_ground))), 2),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, look_at_players()),
        (0, timed(AnimalMakeLove::new(type_id(FROG)), (LOVE_DURATION, LOVE_DURATION))),
        (1, default_timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)))),
        (2, start_attacking()),
        (3, Box::new(OneShot::new(TryFindLand::new(LAND_RANGE, IDLE_SPEED)))),
        (4, Box::new(GateBehavior::run_one(&WALK_ABSENT, choices))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

fn swim() -> ActivityData<MobBehavior> {
    let choices: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(SwimStroll::new(IN_WATER_SPEED))), 1),
        (Box::new(OneShot::new(RandomStroll::stroll_on_land(IDLE_SPEED, true))), 1),
        (look_walk(), 1),
        (Box::new(OneShot::new(TriggerIf::new(in_water))), 5),
    ];
    let gate = GateBehavior::new(&WALK_ABSENT, &[], OrderPolicy::Ordered, RunningPolicy::TryAll, choices);
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, look_at_players()),
        (1, default_timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)))),
        (2, start_attacking()),
        (3, Box::new(OneShot::new(TryFindLand::new(SWIM_LAND_RANGE, SWIM_LAND_SPEED)))),
        (5, Box::new(gate)),
    ];
    ActivityData::prioritized(Activity::Swim, behaviors).requiring(&SWIM_REQUIREMENTS)
}

fn lay_spawn() -> ActivityData<MobBehavior> {
    let choices: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 2),
        (look_walk(), 1),
        (croak(), 2),
        (Box::new(OneShot::new(TriggerIf::new(on_ground))), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, look_at_players()),
        (1, start_attacking()),
        (2, Box::new(OneShot::new(TryFindLandNearLiquid::new(LAY_LAND_RANGE, IDLE_SPEED, FROG_TRIES_TO_FIND_LAND_NEAR)))),
        (3, Box::new(OneShot::new(TryLaySpawnOnFluidNearLand))),
        (4, Box::new(GateBehavior::run_one(&[], choices))),
    ];
    ActivityData::prioritized(Activity::LaySpawn, behaviors).requiring(&LAY_SPAWN_REQUIREMENTS)
}

fn tongue() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> =
        vec![Box::new(OneShot::new(StopAttackingIfTargetInvalid::new())), timed(ShootTongue::default(), (TONGUE_TIME_OUT, TONGUE_TIME_OUT))];
    ActivityData::ranked(Activity::Tongue, 0, behaviors).requiring(&TONGUE_REQUIREMENTS).erasing(&TONGUE_ERASED)
}

fn long_jump() -> ActivityData<MobBehavior> {
    let jump = LongJumpToRandomPos::landing_on(TIME_BETWEEN_LONG_JUMPS, MAX_LONG_JUMP_HEIGHT, MAX_LONG_JUMP_WIDTH, MAX_JUMP_VELOCITY_MULTIPLIER, FrogLanding)
        .preferring(PREFERRED_BLOCKS_CHANCE);
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(LongJumpMidJump::new(TIME_BETWEEN_LONG_JUMPS), (MID_JUMP_TIME_OUT, MID_JUMP_TIME_OUT))),
        (1, timed(jump, (RANDOM_JUMP_TIME_OUT, RANDOM_JUMP_TIME_OUT))),
    ];
    ActivityData::prioritized(Activity::LongJump, behaviors).requiring(&LONG_JUMP_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> =
        vec![Box::new(NearestLivingEntitySensor), Box::new(HurtBySensor), Box::new(FrogAttackablesSensor), Box::new(TemptingSensor), Box::new(IsInWaterSensor)];
    let activities = vec![core(), idle(), swim(), lay_spawn(), tongue(), long_jump()];
    let (brain, mind) = Brain::build::<MobCtx<'_>>(sensors, activities, packed, random);
    Thinker { mind, brain }
}

pub fn has_tongue_target(entity: &Entity, store: &crate::game::entities::Entities) -> bool {
    matches!(entity.behavior, Behavior::Mob(ref mob) if matches!(mob.kind, MobKind::Frog(_)))
        && tongue_target(&entity.data).is_some_and(|id| store.get(id).is_some())
}
