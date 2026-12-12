use calcite_math::JavaFloat;
use calcite_data::ContactDamage;
use calcite_data::attribute_ids::KNOCKBACK_RESISTANCE;

use super::super::{mob_mut, state};
use super::sulfur_knockback::normalize;
use super::sulfur_life::{sulfur, sulfur_of_mut, swallowed};
use super::sulfur_swallow::plain_sound;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

const REACH: f32 = 1.3;
const RIDING_SPEED_SCALE: f32 = 0.16;
const WALKING_SPEED_SCALE: f32 = 0.3;
const SPEED_FACTOR: f64 = 2.0;
const MAX_SPEED: f64 = 0.5;
const LIFT: f32 = 0.3;
const TICKS_PER_SECOND: f32 = 20.0;

pub struct Pusher {
    pub position: [f64; 3],
    pub height: f64,
    pub known_speed: [f64; 3],
    pub riding: bool,
}

pub fn contact_hits(entity: &mut Entity) -> Vec<(ContactDamage, f32)> {
    let damages = sulfur(entity).map(|sulfur| sulfur.contact_damages.clone()).unwrap_or_default();
    damages.into_iter().map(|damage| (damage, damage.amount.sample(&mut entity.random))).collect()
}

pub fn push_by_player(entity: &mut Entity, pusher: &Pusher, effects: &mut Vec<Effect>) -> Option<Vec<(ContactDamage, f32)>> {
    if !swallowed(entity) {
        return None;
    }
    let [x, y, z] = entity.body.position;
    let [dx, dz] = [x - pusher.position[0], z - pusher.position[2]];
    let bottom = y;
    let top = bottom + f64::from(entity.size().height);
    let feet = pusher.position[1];
    if (dx * dx + dz * dz).sqrt() >= f64::from(REACH) || feet > top || feet + pusher.height <= bottom {
        return None;
    }
    let knockback = (1.0 - state(entity)?.living.attributes.value(KNOCKBACK_RESISTANCE)).max(0.0);
    let [nx, _, nz] = normalize([dx, 0.0, dz]).map(|axis| axis * knockback);
    let scale = if pusher.riding { RIDING_SPEED_SCALE } else { WALKING_SPEED_SCALE };
    let [sx, sy, sz] = pusher.known_speed;
    let speed = ((sx * sx + sy * sy + sz * sz).sqrt() * SPEED_FACTOR * f64::from(scale)).java_clamp(0.0, MAX_SPEED);
    let lift = if entity.body.on_ground { knockback * f64::from(LIFT) } else { 0.0 };
    let velocity = [nx * speed, lift * speed, nz * speed];
    entity.body.needs_sync = true;
    let sounds = sulfur(entity)?.sounds;
    let threshold = sounds.push_threshold * sounds.push_threshold;
    let strength = velocity.iter().map(|axis| axis * axis).sum::<f64>();
    let sulfur = sulfur_of_mut(mob_mut(&mut entity.behavior))?;
    if let Some(push) = sounds.push
        && strength > f64::from(threshold)
        && sulfur.push_sound_cooldown <= 0
    {
        sulfur.push_sound_cooldown = (sounds.push_cooldown * TICKS_PER_SECOND) as i32;
        effects.extend(plain_sound(entity, push));
    }
    let delta = &mut entity.body.delta;
    *delta = [delta[0] + velocity[0], delta[1] + velocity[1], delta[2] + velocity[2]];
    Some(contact_hits(entity))
}
