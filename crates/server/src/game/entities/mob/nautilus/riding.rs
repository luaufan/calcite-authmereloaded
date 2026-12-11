use calcite_math::JavaFloat;
use calcite_ai::PlayerGlimpse;
use calcite_data::effect_ids::BREATH_OF_THE_NAUTILUS;
use calcite_data::entity_data_ids::ABSTRACT_NAUTILUS_DASH;
use calcite_java::mth;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use calcite_items::EquipmentSlot;

use super::super::fauna::is_tame;
use super::super::voice::sound_effect;
use super::super::wearing::{can_use_slot, is_saddled};
use super::super::{mob_mut, state};
use super::{is_nautilus, nautilus, nautilus_mut, saddle_sound, under_water};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::world::containers::MountFacts;
use crate::game::entities::game_event;
use crate::game::entities::tick::Effect;
use crate::game::play::EffectInstance;
use crate::world::Level;

pub const BREATH: usize = BREATH_OF_THE_NAUTILUS;
const ENTITY_ACTION: &str = "minecraft:entity_action";
const BREATH_TICKS: i32 = 60;
const BREATH_REFRESH: i64 = 40;
const DASH_COOLDOWN: i32 = 40;
const DASH_HELD_UNTIL: i32 = 35;
const TURN_SPEED: f32 = 0.5;
const RIDDEN_PITCH: f32 = 0.5;
const FULL_TURN: f32 = 360.0;
const MAX_PITCH: f32 = 90.0;
const BUBBLE_PROBABILITY_MULTIPLIER: f64 = 2.0;
const BUBBLE_PROBABILITY_MIN: f32 = 0.15;
const BUBBLE_PROBABILITY_MAX: f64 = 1.0;
const INVENTORY: u32 = 0;

pub fn breath() -> EffectInstance {
    EffectInstance::new(BREATH, BREATH_TICKS, 0, true, true)
}

pub fn controller(entity: &Entity, is_player: impl Fn(i32) -> bool) -> Option<i32> {
    nautilus(entity)?;
    let first = *entity.passengers.first()?;
    (is_saddled(entity) && is_player(first)).then_some(first)
}

pub fn mount_facts(entity: &Entity) -> Option<MountFacts> {
    nautilus(entity)?;
    Some(MountFacts {
        kind: entity.kind as u32,
        silent: entity.data.boolean(SILENT),
        first_tick: entity.tick_count == 0,
        saddle_usable: can_use_slot(entity, EquipmentSlot::Saddle),
        body_usable: can_use_slot(entity, EquipmentSlot::Body),
        saddle_sound: saddle_sound(entity, EquipmentSlot::Saddle)?,
        source: state(entity)?.sound_source(),
        inventory: INVENTORY,
    })
}

pub fn opens_inventory(entity: &Entity, player: i32) -> bool {
    is_nautilus(entity) && (entity.passengers.is_empty() || entity.passengers.contains(&player)) && is_tame(&entity.data)
}

pub fn ride_tried(entity: &mut Entity) {
    if is_nautilus(entity) && entity.passengers.is_empty() {
        mob_mut(&mut entity.behavior).home = None;
    }
}

pub fn tick_ridden(entity: &mut Entity, [rider_y_rot, rider_x_rot]: [f32; 2]) -> bool {
    if !is_nautilus(entity) {
        return false;
    }
    let y_rot = entity.body.rotation[0];
    let turned = y_rot + mth::wrap_degrees(rider_y_rot - y_rot) * TURN_SPEED;
    let pitch = rider_x_rot * RIDDEN_PITCH;
    if turned.is_finite() {
        entity.body.rotation[0] = turned % FULL_TURN;
    }
    if pitch.is_finite() {
        entity.body.rotation[1] = (pitch % FULL_TURN).java_clamp(-MAX_PITCH, MAX_PITCH);
    }
    entity.body.head = turned;
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.y_rot_o = turned;
    living.y_body_rot = turned;
    true
}

fn dashing(entity: &Entity) -> bool {
    entity.data.boolean(ABSTRACT_NAUTILUS_DASH)
}

fn set_dashing(entity: &mut Entity, dash: bool) {
    if dashing(entity) == dash {
        return;
    }
    entity.data.set(ABSTRACT_NAUTILUS_DASH, EntityValue::Bool(dash));
    let first_tick = entity.first_tick;
    if let Some(nautilus) = nautilus_mut(entity).filter(|_| !first_tick)
        && nautilus.dash_cooldown == 0
    {
        nautilus.dash_cooldown = DASH_COOLDOWN;
    }
}

fn voiced(entity: &mut Entity, sound: u32, effects: &mut Vec<Effect>) {
    let Entity { data, behavior, random, body, .. } = entity;
    let voicing = mob_mut(behavior).voicing();
    effects.extend(sound_effect(data, random, body.position, sound, &voicing));
}

pub fn handle_start_jump(entity: &mut Entity, amount: i32) -> Vec<Effect> {
    let mut effects = Vec::new();
    let Some(sound) = nautilus(entity).map(|nautilus| nautilus.dash_sound(under_water(entity), false)) else {
        return effects;
    };
    if !is_saddled(entity) || amount <= 0 {
        return effects;
    }
    voiced(entity, sound, &mut effects);
    effects.push(game_event(entity, ENTITY_ACTION));
    set_dashing(entity, true);
    effects
}

pub fn tick_end(entity: &mut Entity, players: &[PlayerGlimpse], level: &Level, effects: &mut Vec<Effect>) {
    if !is_nautilus(entity) {
        return;
    }
    if let Some(&rider) = entity.passengers.first().filter(|&&rider| players.iter().any(|player| player.glimpse.id == rider)) {
        effects.push(Effect::Breathe(rider, level.game_time() % BREATH_REFRESH == 0));
    }
    let cooldown = nautilus(entity).map_or(0, |nautilus| nautilus.dash_cooldown);
    if dashing(entity) && cooldown < DASH_HELD_UNTIL {
        set_dashing(entity, false);
    }
    let under = under_water(entity);
    if let Some(nautilus) = nautilus_mut(entity).filter(|nautilus| nautilus.dash_cooldown > 0) {
        nautilus.dash_cooldown -= 1;
        if nautilus.dash_cooldown == 0 {
            let sound = nautilus.dash_sound(under, true);
            voiced(entity, sound, effects);
        }
    }
    if entity.in_water() {
        bubbles(entity);
    }
}

fn bubbles(entity: &mut Entity) {
    let [x, y, z] = entity.body.delta;
    let speed = (x * x + y * y + z * z).sqrt();
    let probability = (speed * BUBBLE_PROBABILITY_MULTIPLIER).java_clamp(f64::from(BUBBLE_PROBABILITY_MIN), BUBBLE_PROBABILITY_MAX);
    if f64::from(entity.random.next_float()) < probability {
        entity.random.next_double();
        entity.random.next_float();
        entity.random.next_float();
        entity.random.next_float();
    }
}
