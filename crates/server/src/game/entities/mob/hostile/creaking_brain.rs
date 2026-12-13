use calcite_ai::brain::behaviors::{
    LookAtTargetSink, Lookable, MeleeAttack, MoveToTargetSink, RandomStroll, SetEntityLookTargetSometimes, SetWalkTargetFromAttackTargetIfTargetOutOfReach,
    SetWalkTargetFromLookTarget, StartAttacking, StopAttackingIfTargetInvalid,
};
use calcite_ai::brain::keys::NEAREST_VISIBLE_ATTACKABLE_PLAYER;
use calcite_ai::brain::mobs::creaking::{
    ATTACK_INTERVAL, CreakingSwim, CreakingView, FIGHT_SPEED, IDLE_DURATION, IDLE_SPEED, LOOK_DISTANCE, LOOK_DURATION, LOOK_INTERVAL, LOOK_WALK_CLOSE_ENOUGH,
    still_valid,
};
use calcite_ai::brain::sensors::{NearestLivingEntitySensor, PlayerSensor};
use calcite_ai::brain::{Activity, ActivityData, Brain, BrainView, DoNothing, EntityRef, Fixed, GateBehavior, Ignore, MemoryKind, MemoryStatus, OneShot, PackedMemory, Trigger};
use calcite_random::LegacyRandom;

use super::super::brain_build::{default_timed, timed};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor};

const WALK_DURATION: (i32, i32) = (150, 250);
const FIGHT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AttackTarget, MemoryStatus::ValuePresent)];

fn one_shot<T: for<'a> Trigger<MobCtx<'a>> + 'static>(trigger: T) -> Box<MobBehavior> {
    Box::new(OneShot::new(trigger))
}

fn activated(mob: &MobCtx) -> bool {
    mob.activated()
}

fn unfrozen(mob: &MobCtx) -> bool {
    mob.unfrozen()
}

fn nearest_attackable_player(mob: &mut MobCtx) -> Option<i32> {
    mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER).map(|EntityRef(player)| player)
}

fn invalid(mob: &mut MobCtx, target: i32) -> bool {
    !still_valid(mob, target)
}

fn core() -> ActivityData<MobBehavior> {
    let behaviors = vec![default_timed(CreakingSwim::new()), timed(LookAtTargetSink, LOOK_DURATION), timed(MoveToTargetSink::default(), WALK_DURATION)];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let (min, max) = IDLE_DURATION;
    let wander: Vec<(Box<MobBehavior>, i32)> = vec![
        (one_shot(RandomStroll::stroll(IDLE_SPEED)), 2),
        (one_shot(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH)), 2),
        (Box::new(DoNothing::new(min, max)), 1),
    ];
    let behaviors = vec![
        one_shot(StartAttacking::when(activated, nearest_attackable_player)),
        one_shot(SetEntityLookTargetSometimes::new(Lookable::Any, LOOK_DISTANCE, LOOK_INTERVAL)),
        Box::new(GateBehavior::run_one(&[], wander)) as Box<MobBehavior>,
    ];
    ActivityData::ranked(Activity::Idle, 10, behaviors)
}

fn fight() -> ActivityData<MobBehavior> {
    let behaviors = vec![
        one_shot(SetWalkTargetFromAttackTargetIfTargetOutOfReach::new(Fixed(FIGHT_SPEED))),
        one_shot(MeleeAttack::when(unfrozen, ATTACK_INTERVAL)),
        one_shot(StopAttackingIfTargetInvalid::with(invalid, Ignore, true)),
    ];
    ActivityData::ranked(Activity::Fight, 10, behaviors).requiring(&FIGHT_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<MobSensor>> = vec![Box::new(NearestLivingEntitySensor), Box::new(PlayerSensor)];
    let activities = vec![core(), idle(), fight()];
    let (brain, mind) = Brain::build::<MobCtx<'_>>(sensors, activities, packed, random);
    Thinker { mind, brain }
}
