use calcite_ai::brain::mobs::sniffer::{DIGGING, FEELING_HAPPY, IDLING, SCENTING, SEARCHING};
use calcite_data::data_serializers;
use calcite_data::entity_data_ids::SNIFFER_DATA_STATE;
use calcite_items::ItemStack;
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;

use super::ageable::{Animal, in_item_tag};
use super::interact::stack_of;
use super::voice::{Voice, sound_id};
use super::{MobKind, MobState, mob_mut};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::resize::refit;
use crate::game::play::body::{Body, Footstep, Physique, Place, StepSound};
use crate::physics::Dimensions;
use crate::world::Level;

pub const SNIFFER: &str = "minecraft:sniffer";
pub const BABY_START_AGE: i32 = -48000;
pub const MAX_HEAD_Y_ROT: i32 = 50;
pub const BLOCKED_MALUS: f32 = -1.0;
pub const EGG_PLOP_SPREAD: f32 = 0.2;
pub const EGG_PLOP_PITCH: f32 = 0.5;
const BABY_SCALE: f32 = 0.5;
const DIGGING_HEIGHT_OFFSET: f32 = 0.4;
const DIGGING_EYE_HEIGHT: f32 = 0.81;
const FOOD: &str = "minecraft:sniffer_food";
const EGG: &str = "minecraft:sniffer_egg";
const EGG_PLOP_SOUND: &str = "minecraft:block.sniffer_egg.plop";
const EAT_SOUND: &str = "minecraft:entity.sniffer.eat";
const STEP_SOUND: &str = "minecraft:entity.sniffer.step";
const STEP_VOLUME: f32 = 0.15;
const PITCH: f32 = 1.0;
const VOLUME: f32 = 1.0;
const NUDGE_SPEED: f32 = 0.1;
const NUDGE_BELOW: f64 = 0.01;
const FORWARD: [f32; 3] = [0.0, 0.0, 1.0];

#[derive(Default)]
pub struct Sniffer {
    pub animal: Animal,
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    mob.navigation.malus.set(PathType::Water, BLOCKED_MALUS);
    mob.navigation.malus.set(PathType::OnTopOfPowderSnow, BLOCKED_MALUS);
    mob.navigation.malus.set(PathType::DamageCautious, BLOCKED_MALUS);
    mob.navigation.restored_water_malus = Some(BLOCKED_MALUS);
}

pub fn is_sniffer(entity: &Entity) -> bool {
    super::state(entity).is_some_and(|mob| matches!(mob.kind, MobKind::Sniffer(_)))
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn state(data: &SynchedData) -> i32 {
    match data.get(SNIFFER_DATA_STATE) {
        EntityValue::Id(_, state) => *state,
        _ => 0,
    }
}

pub fn state_value(state: i32) -> EntityValue {
    EntityValue::Id(i32::from(data_serializers::SNIFFER_STATE), state)
}

fn scaled(size: Dimensions, scale: f32) -> Dimensions {
    Dimensions { width: size.width * scale, height: size.height * scale, eye_height: size.eye_height * scale }
}

pub fn digging(data: &SynchedData) -> bool {
    state(data) == DIGGING
}

pub fn dimensions(adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
    dimensions_in(adult, baby, state(data))
}

pub fn dimensions_in(adult: Dimensions, baby: bool, state: i32) -> Dimensions {
    let scale = if baby { BABY_SCALE } else { 1.0 };
    if state == DIGGING {
        let digging = Dimensions { width: adult.width, height: adult.height - DIGGING_HEIGHT_OFFSET, eye_height: DIGGING_EYE_HEIGHT };
        return scaled(digging, scale);
    }
    scaled(adult, scale)
}

pub fn set_state(entity: &mut Entity, level: &Level, next: i32) {
    let old = entity.size();
    entity.data.set(SNIFFER_DATA_STATE, state_value(next));
    refit(entity, level, old);
}

pub fn died(entity: &mut Entity, level: &Level) {
    if is_sniffer(entity) {
        set_state(entity, level, IDLING);
    }
}

pub fn voice(data: &SynchedData, voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient if matches!(state(data), DIGGING | SEARCHING) => return None,
        Voice::Ambient => "minecraft:entity.sniffer.idle",
        Voice::Hurt => "minecraft:entity.sniffer.hurt",
        Voice::Death => "minecraft:entity.sniffer.death",
        Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch: PITCH }
}

pub fn eat_sound() -> u32 {
    sound_id(EAT_SOUND)
}

pub fn egg() -> ItemStack {
    stack_of(EGG)
}

pub fn plop(position: [f64; 3], pitch: f32) -> Footstep {
    Footstep { sound: sound_id(EGG_PLOP_SOUND).into(), volume: VOLUME, pitch, position }
}

pub fn can_mate_in(state: i32) -> bool {
    matches!(state, IDLING | FEELING_HAPPY | SCENTING)
}

pub fn jump_from_ground(entity: &mut Entity, place: &Place, physique: &Physique) {
    let Entity { body, behavior, .. } = entity;
    body.jump_from_ground(place, physique);
    if mob_mut(behavior).controls.movement.speed_modifier() > 0.0 {
        nudge(body);
    }
}

fn nudge(body: &mut Body) {
    let [x, _, z] = body.delta;
    if x * x + z * z < NUDGE_BELOW {
        body.move_relative(NUDGE_SPEED, FORWARD);
    }
}
