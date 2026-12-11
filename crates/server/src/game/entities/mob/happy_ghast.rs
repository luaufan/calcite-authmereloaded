use calcite_ai::{FloatGoal, LookControl, LookStyle, MoveControl, MoveStyle, RandomFloatAroundGoal, TemptGoal};
use calcite_data::entity_data_ids::HAPPY_GHAST_STAYS_STILL;
use calcite_items::EquipmentSlot;
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::NavigationKind;
use calcite_protocol::play::EntityValue;

use super::ageable::{Animal, in_item_tag};
use super::interact::{Held, Interacted, Interactor, Swing, equip_on_target};
use super::navigation::Navigation;
use super::voice::{Voice, sound_id};
use super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;

pub const HAPPY_GHAST: &str = "minecraft:happy_ghast";
pub const MAX_CLUSTER_SIZE: i32 = 1;
pub const MAX_PASSENGERS: usize = 4;
pub const BABY_SCALE: f32 = 0.2375;
pub const MAX_SCALE: f32 = 1.0;
pub const VOICE_PITCH: f32 = 1.0;
pub const MAX_STILL_TIMEOUT: i32 = 10;
pub const LEASH_SNAP_DISTANCE: f64 = 16.0;
pub const LEASH_ELASTIC_DISTANCE: f64 = 10.0;
const BABY_EYE_HEIGHT: f32 = 0.46875;
const ADULT_VOLUME: f32 = 4.0;
const BABY_VOLUME: f32 = 1.0;
const VEHICLE_AMBIENT_SCALE: i32 = 6;
const FOOD: &str = "minecraft:happy_ghast_food";
const TEMPT_ITEMS: &str = "minecraft:happy_ghast_tempt_items";
const FLOAT_PRIORITY: i32 = 3;
const TEMPT_PRIORITY: i32 = 4;
const WANDER_PRIORITY: i32 = 5;
const TEMPT_SPEED: f64 = 1.0;
const TEMPT_STOP_DISTANCE: f64 = 7.0;
const WANDER_GROUND_DISTANCE: i32 = 16;
const BABY_MAX_TURN: i32 = 180;
const BABY_REQUIRED_PATH_LENGTH: f32 = 48.0;
const STILL_TIMEOUT: &str = "still_timeout";
const FLIGHT_SCALE: f32 = 5.0;
const FLIGHT_DIVISOR: f32 = 3.0;
const NO_WALK_TARGET: f32 = 0.0;
const HOVER_WALK_TARGET: f32 = 10.0;
const AIR_WALK_TARGET: f32 = 5.0;

pub struct HappyGhast {
    pub animal: Animal,
    pub still_timeout: i32,
    pub leash_holder_time: i32,
    pub precise: bool,
    pub known_passengers: usize,
    adult_setup: bool,
    pub(super) halt_brain: bool,
}

impl Default for HappyGhast {
    fn default() -> HappyGhast {
        HappyGhast { animal: Animal::default(), still_timeout: 0, leash_holder_time: 0, precise: false, known_passengers: 0, adult_setup: true, halt_brain: false }
    }
}

impl HappyGhast {
    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(STILL_TIMEOUT, Tag::Int(self.still_timeout));
    }
}

pub fn constructed(mob: &mut MobState) {
    install_adult_controls(mob);
    register_goals(mob);
}

fn install_adult_controls(mob: &mut MobState) {
    mob.controls.movement = MoveControl::default();
    mob.controls.movement.style = MoveStyle::Ghast { float_duration: 0, careful: true, stopped: false };
    mob.controls.look = LookControl::default();
    mob.controls.look.style = LookStyle::HappyGhast { still: false };
}

fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(FLOAT_PRIORITY, Box::new(FloatGoal::unless_still()));
    goals.add_goal(TEMPT_PRIORITY, Box::new(TemptGoal::for_non_pathfinders(TEMPT_SPEED, false, TEMPT_STOP_DISTANCE)));
    goals.add_goal(WANDER_PRIORITY, Box::new(RandomFloatAroundGoal::new(WANDER_GROUND_DISTANCE)));
}

fn adult_setup(mob: &mut MobState) {
    install_adult_controls(mob);
    mob.navigation.path = Navigation::ground(&mob.living).path;
    mob.selectors.goals.remove_where(|_| true);
    register_goals(mob);
    if let Some(thinker) = mob.thinker.as_deref_mut() {
        thinker.mind.memories.clear();
    }
}

fn baby_setup(mob: &mut MobState, data: &mut SynchedData) {
    mob.controls.movement = MoveControl::default();
    mob.controls.movement.style = MoveStyle::Flying { max_turn: BABY_MAX_TURN, hovers_in_place: true };
    mob.controls.look = LookControl::default();
    let follow_range = mob.living.attributes.value(calcite_data::attribute_ids::FOLLOW_RANGE);
    let path = &mut mob.navigation.path;
    *path = Navigation::of(NavigationKind::BabyHappyGhast, &mob.living).path;
    path.set_can_open_doors(false);
    path.set_can_float(true);
    path.set_required_path_length_for(BABY_REQUIRED_PATH_LENGTH, follow_range);
    mob.selectors.goals.remove_where(|_| true);
    if let MobKind::HappyGhast(ghast) = &mut mob.kind {
        ghast.still_timeout = 0;
    }
    data.set(HAPPY_GHAST_STAYS_STILL, EntityValue::Bool(false));
}

pub fn follow_age(mob: &mut MobState, data: &mut SynchedData) {
    let baby = mob.baby();
    let MobKind::HappyGhast(ghast) = &mut mob.kind else {
        return;
    };
    if baby != ghast.adult_setup {
        return;
    }
    ghast.adult_setup = !baby;
    ghast.halt_brain = !baby;
    if baby {
        baby_setup(mob, data);
    } else {
        adult_setup(mob);
    }
}

pub fn follow_entity_age(entity: &mut Entity) {
    let Entity { behavior, data, .. } = entity;
    if let Behavior::Mob(mob) = behavior {
        follow_age(mob, data);
    }
}

pub fn load(mob: &mut MobState, tag: &Compound, data: &mut SynchedData) {
    follow_age(mob, data);
    let MobKind::HappyGhast(ghast) = &mut mob.kind else {
        return;
    };
    ghast.still_timeout = tag.int(STILL_TIMEOUT).unwrap_or(0);
    data.set(HAPPY_GHAST_STAYS_STILL, EntityValue::Bool(ghast.still_timeout > 0));
}

pub fn ghast_of(entity: &Entity) -> Option<&HappyGhast> {
    match &super::state(entity)?.kind {
        MobKind::HappyGhast(ghast) => Some(ghast),
        _ => None,
    }
}

pub fn ghast_of_mut(entity: &mut Entity) -> Option<&mut HappyGhast> {
    match &mut super::state_mut(entity)?.kind {
        MobKind::HappyGhast(ghast) => Some(ghast),
        _ => None,
    }
}

pub fn is_happy_ghast(entity: &Entity) -> bool {
    ghast_of(entity).is_some()
}

pub fn breathes_under_water(entity: &Entity) -> bool {
    is_happy_ghast(entity) && super::state(entity).is_some_and(MobState::baby)
}

pub fn flying_vehicle(entity: &Entity) -> bool {
    is_happy_ghast(entity) && super::state(entity).is_some_and(|mob| !mob.baby())
}

pub fn on_still_timeout(entity: &Entity) -> bool {
    ghast_of(entity).is_some_and(|ghast| entity.data.boolean(HAPPY_GHAST_STAYS_STILL) || ghast.still_timeout > 0)
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

fn is_tempt_item(item: u32) -> bool {
    in_item_tag(item, TEMPT_ITEMS)
}

pub fn lure(baby: bool, harnessed: bool) -> fn(u32) -> bool {
    if !harnessed && !baby { is_tempt_item } else { is_food }
}

pub fn harnessed(entity: &Entity) -> bool {
    let body = super::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::Body));
    body.is_some_and(|stack| super::wearing::equippable_in_slot(entity, stack, EquipmentSlot::Body))
}

pub fn dimensions(adult: Dimensions, baby: bool) -> Dimensions {
    if !baby {
        return adult;
    }
    Dimensions { width: adult.width * BABY_SCALE, height: adult.height * BABY_SCALE, eye_height: BABY_EYE_HEIGHT }
}

pub fn flight_speed(flying_speed: f64) -> f32 {
    flying_speed as f32 * FLIGHT_SCALE / FLIGHT_DIVISOR
}

pub fn sound_volume(baby: bool) -> f32 {
    if baby { BABY_VOLUME } else { ADULT_VOLUME }
}

pub fn ambient_interval(interval: i32, carrying: bool) -> i32 {
    if carrying { interval * VEHICLE_AMBIENT_SCALE } else { interval }
}

pub fn voice(baby: bool, voice: Voice) -> Option<u32> {
    let name = match (baby, voice) {
        (true, Voice::Ambient) => "minecraft:entity.ghastling.ambient",
        (true, Voice::Hurt) => "minecraft:entity.ghastling.hurt",
        (true, Voice::Death) => "minecraft:entity.ghastling.death",
        (false, Voice::Ambient) => "minecraft:entity.happy_ghast.ambient",
        (false, Voice::Hurt) => "minecraft:entity.happy_ghast.hurt",
        (false, Voice::Death) => "minecraft:entity.happy_ghast.death",
        (_, Voice::Eat | Voice::Step) => return None,
    };
    Some(sound_id(name))
}

pub fn walk_target_value(level: &dyn SpawnView, [x, y, z]: [i32; 3]) -> f32 {
    let empty = |y: i32| level.block([x, y, z]).is_air();
    if !empty(y) {
        NO_WALK_TARGET
    } else if empty(y - 1) && !empty(y - 2) {
        HOVER_WALK_TARGET
    } else {
        AIR_WALK_TARGET
    }
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if super::state(entity)?.baby() {
        return None;
    }
    if !player.held.is_empty() {
        let equipped = equip_on_target(entity, player.held);
        if equipped.swing.is_some() {
            return Some(equipped);
        }
    }
    let rides = harnessed(entity) && !player.secondary;
    rides.then(|| Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: vec![Effect::Ride(player.uuid)] })
}

pub fn collidable(entity: &Entity, other: Option<&Entity>) -> bool {
    let Some(mob) = super::state(entity).filter(|mob| matches!(mob.kind, MobKind::HappyGhast(_))) else {
        return false;
    };
    if mob.baby() || !super::tick::alive(entity) {
        return false;
    }
    !entity.passengers.is_empty() && other.is_some_and(is_happy_ghast) || on_still_timeout(entity)
}

pub fn precise(entity: &Entity) -> bool {
    ghast_of(entity).is_some_and(|ghast| ghast.precise)
}

pub fn on_elastic_leash_pull(entity: &mut Entity) {
    if is_happy_ghast(entity)
        && let Some(mob) = super::state_mut(entity)
    {
        mob.controls.movement.set_wait();
    }
}

pub fn controller(entity: &Entity, is_player: impl Fn(i32) -> bool) -> Option<i32> {
    is_happy_ghast(entity).then_some(())?;
    let first = *entity.passengers.first()?;
    (harnessed(entity) && !on_still_timeout(entity) && is_player(first)).then_some(first)
}
