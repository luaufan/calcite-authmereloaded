use calcite_ai::brain::behaviors::{
    AnimalMakeLove, BabyFollowAdult, CountDownCooldownTicks, FollowTemptation, LookAtTargetSink, Lookable, RandomLookAround, RandomStroll,
    SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, Swim,
};
use calcite_ai::brain::keys::{DANGER_DETECTED_RECENTLY, GAZE_COOLDOWN_TICKS, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::mobs::armadillo::{
    ArmadilloBallUp, ArmadilloMoveToTarget, ArmadilloPanic, ArmadilloState, BALL_UP_STAY_IN_STATE, DANGER_TIME_TO_LIVE, PANIC_REQUIREMENTS,
    RollingOut, SCARE_SCAN_RATE,
};
use calcite_ai::brain::sensors::{AdultSensor, HurtBySensor, NearestLivingEntitySensor, TemptingSensor};
use calcite_ai::brain::{Activity, ActivityData, Brain, DoNothing, Fixed, GateBehavior, Living, MemoryStatus, MobSensor, OneShot, PackedMemory, Timed};
use calcite_data::data_serializers;
use calcite_data::entity_data_ids::ARMADILLO_ARMADILLO_STATE;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::{Animal, in_item_tag};
use super::thinker::Thinker;
use super::brain_build::{timed, type_id};
use super::view::MobCtx;
use super::voice::{Voice, sound_id};
use super::{MobBehavior, MobSensor as BoxedSensor};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;

pub const ARMADILLO: &str = "minecraft:armadillo";
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 0.7 * 0.6,
    height: 0.65 * 0.6,
    eye_height: 0.21875,
};
pub const SHED_TABLE: &str = "minecraft:gameplay/armadillo_shed";
const PLAYER: &str = "minecraft:player";
const FOOD: &str = "minecraft:armadillo_food";
const SCUTE_TIME_MIN: i32 = 20 * 60 * 5;
const MAX_HEAD_Y_ROT: i32 = 32;
const SCARED_HEAD_Y_ROT: i32 = 0;
const STEP_SOUND: &str = "minecraft:entity.armadillo.step";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const SWIM_CHANCE: f32 = 0.8;
const LOOK_MIN: i32 = 45;
const LOOK_MAX: i32 = 90;
const PLAYER_LOOK_DISTANCE: f32 = 6.0;
const PLAYER_LOOK_INTERVAL: (i32, i32) = (30, 60);
const LOVE_SPEED: f32 = 1.0;
const LOVE_CLOSE_ENOUGH: i32 = 1;
const LOVE_DURATION: i32 = 110;
const TEMPTED_SPEED: f32 = 1.25;
const BABY_TEMPT_CLOSE_ENOUGH: f64 = 1.0;
const ADULT_TEMPT_CLOSE_ENOUGH: f64 = 2.0;
const ADULT_FOLLOW_RANGE: (i32, i32) = (5, 16);
const FOLLOWING_ADULT_SPEED: f32 = 1.25;
const GAZE_INTERVAL: (i32, i32) = (150, 250);
const GAZE_MAX_YAW: f32 = 30.0;
const IDLE_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE_MIN: i32 = 30;
const IDLE_MAX: i32 = 60;
const PANIC_MIN: i32 = 100;
const PANIC_MAX: i32 = 120;
const WALK_MIN: i32 = 150;
const WALK_MAX: i32 = 250;
const WALK_ABSENT: [(calcite_ai::brain::MemoryKind, MemoryStatus); 1] = [(calcite_ai::brain::MemoryKind::WalkTarget, MemoryStatus::ValueAbsent)];

#[derive(Default)]
pub struct Shell {
    pub state: ArmadilloState,
    pub in_state_ticks: i64,
    pub scute_time: i32,
    pub shed_due: bool,
}

#[derive(Default)]
pub struct Armadillo {
    pub animal: Animal,
    pub shell: Shell,
}

pub fn pick_next_scute_drop_time(random: &mut LegacyRandom) -> i32 {
    random.next_int_bounded(SCUTE_TIME_MIN) + SCUTE_TIME_MIN
}

impl Shell {
    pub fn constructed(&mut self, random: &mut LegacyRandom) {
        self.scute_time = pick_next_scute_drop_time(random);
    }

    pub fn scared(&self) -> bool {
        self.state.threatened()
    }

    pub fn switch_to_state(&mut self, data: &mut SynchedData, state: ArmadilloState) {
        if self.state != state {
            self.in_state_ticks = 0;
        }
        self.state = state;
        data.set(ARMADILLO_ARMADILLO_STATE, state_value(state));
    }

    pub fn max_head_y_rot(&self) -> i32 {
        if self.scared() { SCARED_HEAD_Y_ROT } else { MAX_HEAD_Y_ROT }
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put("state", Tag::String(self.state.name().to_owned()));
        put("scute_time", Tag::Int(self.scute_time));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        let state = tag.string("state").and_then(ArmadilloState::named).unwrap_or(ArmadilloState::Idle);
        self.switch_to_state(data, state);
        if let Some(time) = tag.int("scute_time") {
            self.scute_time = time;
        }
    }
}

pub fn scared_in(data: &SynchedData) -> bool {
    match data.get(ARMADILLO_ARMADILLO_STATE) {
        EntityValue::Id(_, id) => ArmadilloState::by_id(*id).threatened(),
        _ => false,
    }
}

pub fn state_value(state: ArmadilloState) -> EntityValue {
    EntityValue::Id(i32::from(data_serializers::ARMADILLO_STATE), state.id())
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn voice(shell: &Shell, voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient if shell.scared() => return None,
        Voice::Ambient => "minecraft:entity.armadillo.ambient",
        Voice::Hurt if shell.scared() => "minecraft:entity.armadillo.hurt_reduced",
        Voice::Hurt => "minecraft:entity.armadillo.hurt",
        Voice::Death => "minecraft:entity.armadillo.death",
        Voice::Eat => "minecraft:entity.armadillo.eat",
        Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}

pub fn hurt_amount(shell: &Shell, amount: f32) -> f32 {
    if shell.scared() { (amount - 1.0) / 2.0 } else { amount }
}

fn tempt_close_enough(mob: &MobCtx) -> f64 {
    if calcite_ai::brain::BrainBody::baby(mob) { BABY_TEMPT_CLOSE_ENOUGH } else { ADULT_TEMPT_CLOSE_ENOUGH }
}

fn scared_by(mob: &MobCtx, living: &Living) -> bool {
    mob.armadillo_scared_by(living)
}

fn can_stay_rolled_up(mob: &MobCtx) -> bool {
    calcite_ai::brain::mobs::armadillo::ArmadilloView::can_stay_rolled_up(mob)
}


fn core() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(Swim::new(SWIM_CHANCE), (default, default)),
        timed(ArmadilloPanic::default(), (PANIC_MIN, PANIC_MAX)),
        timed(LookAtTargetSink, (LOOK_MIN, LOOK_MAX)),
        timed(ArmadilloMoveToTarget::default(), (WALK_MIN, WALK_MAX)),
        timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS), (default, default)),
        timed(CountDownCooldownTicks::new(GAZE_COOLDOWN_TICKS), (default, default)),
        Box::new(OneShot::new(RollingOut)),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let player = Lookable::Kind(type_id(PLAYER));
    let following: Vec<(Box<MobBehavior>, i32)> = vec![
        (timed(FollowTemptation::with(Fixed(TEMPTED_SPEED), tempt_close_enough, false), (default, default)), 1),
        (Box::new(OneShot::new(BabyFollowAdult::new(ADULT_FOLLOW_RANGE, Fixed(FOLLOWING_ADULT_SPEED)))), 1),
    ];
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 1),
        (Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH))), 1),
        (Box::new(DoNothing::new(IDLE_MIN, IDLE_MAX)), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, Box::new(OneShot::new(SetEntityLookTargetSometimes::new(player, PLAYER_LOOK_DISTANCE, PLAYER_LOOK_INTERVAL)))),
        (1, timed(AnimalMakeLove::with(armadillo_kind(), LOVE_SPEED, LOVE_CLOSE_ENOUGH), (LOVE_DURATION, LOVE_DURATION))),
        (2, Box::new(GateBehavior::run_one(&[], following))),
        (3, timed(RandomLookAround::new(GAZE_INTERVAL, GAZE_MAX_YAW, 0.0, 0.0), (default, default))),
        (4, Box::new(GateBehavior::run_one(&WALK_ABSENT, strolling))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors)
}

fn scared() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, timed(ArmadilloBallUp::default(), (BALL_UP_STAY_IN_STATE, BALL_UP_STAY_IN_STATE)))];
    ActivityData::prioritized(Activity::Panic, behaviors).requiring(&PANIC_REQUIREMENTS)
}


fn armadillo_kind() -> u32 {
    type_id(ARMADILLO)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let scare = MobSensor {
        scan_rate: SCARE_SCAN_RATE,
        mob_test: scared_by,
        ready_test: can_stay_rolled_up,
        to_set: DANGER_DETECTED_RECENTLY,
        time_to_live: DANGER_TIME_TO_LIVE,
    };
    let sensors: Vec<Box<BoxedSensor>> = vec![
        Box::new(NearestLivingEntitySensor),
        Box::new(HurtBySensor),
        Box::new(TemptingSensor),
        Box::new(AdultSensor),
        Box::new(scare),
    ];
    let activities = vec![core(), idle(), scared()];
    let (brain, mind) = Brain::build::<MobCtx<'_>>(sensors, activities, packed, random);
    Thinker { mind, brain }
}
