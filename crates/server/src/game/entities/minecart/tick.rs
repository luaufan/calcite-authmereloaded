use std::cell::RefCell;

use calcite_math::JavaFloat;
use calcite_data::game_rule_ids::TNT_EXPLODES;
use calcite_data::damage_type_ids::LAVA;
use calcite_java::mth;
use calcite_random::RandomSource;

use super::kinds::{activate, burn_fuel, fall_blast, tick_fuse};
use super::track::{Rider, Track, align, boost, exit_height, rail_or_below, rail_position, slope_speed, turn_at_border};
use super::{CartKind, Contacts, gravity, physique, push_and_pickup, state, state_mut};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vehicle;
use crate::game::entities::landing::{fall_on_inert, fall_to_passengers, hit_ground};
use crate::game::play::body::Landing;
use crate::game::play::DamageSource;
use crate::game::play::body::{Footstep, Place};
use crate::game::sounds::sound_id;
use crate::world::World;
use crate::world::rails::is_rail;
use crate::world::redstone::container_signal;

const ACTIVATOR_RAIL: &str = "minecraft:activator_rail";
const POWERED: &str = "powered";
const WATER_SPEED: f64 = 0.2;
const LAND_SPEED: f64 = 0.4;
const FURNACE_WATER_SCALE: f64 = 0.75;
const FURNACE_LAND_SCALE: f64 = 0.5;
const GROUND_SCALE: f64 = 0.5;
pub(super) const AIR_DRAG: f32 = 0.95;
const WATER_SLOWDOWN: f32 = 0.95;
const RIDDEN_SLOWDOWN: f64 = 0.997;
const EMPTY_SLOWDOWN: f64 = 0.96;
const NEW_EMPTY_SLOWDOWN: f64 = 0.975;
const FURNACE_PUSH_EPSILON: f64 = 1.0e-7;
const FURNACE_PUSHED: f64 = 0.8;
const FURNACE_COASTING: f64 = 0.98;
const FURNACE_WATER: f64 = 0.1;
const PUSH_CHECK: f64 = 1.0e-4;
const MOVEMENT_CHECK: f64 = 0.001;
const CONTAINER_KEEP: f32 = 0.98;
const EMPTINESS_STEP: f32 = 0.001;
const MAX_SIGNAL: i32 = 15;
const TURN_THRESHOLD: f64 = 0.001;
const FLIP_ANGLE: f32 = 170.0;
const HALF_TURN: f32 = 180.0;
const FULL_TURN: f32 = 360.0;
const BELOW_WORLD: i32 = 64;
const LAVA_IGNITE_TICKS: i32 = 300;
const LAVA_DAMAGE: f32 = 4.0;
const LAVA_FALL_DAMPING: f64 = 0.5;
const BURN_VOLUME: f32 = 0.4;
const BURN_PITCH: f32 = 2.0;
const BURN_SPREAD: f32 = 0.4;
const BURN_SOUND: &str = "minecraft:entity.generic.burn";
const NEUTRAL: i32 = 6;

pub struct CartAround<'a> {
    pub world: &'a World,
    pub level: usize,
    pub rider: Option<[f64; 3]>,
    pub tnt_explodes: bool,
    pub experimental: bool,
    pub max_minecart_speed: i32,
    pub contacts: &'a RefCell<Contacts<'a>>,
}

pub struct Resume {
    old_position: [f64; 3],
    old_y_rot: f32,
}

pub fn tick(entity: &mut Entity, around: &CartAround, effects: &mut Vec<Effect>) -> Option<Resume> {
    vehicle::heal(entity);
    let min_y = around.world.levels[around.level].dimension_type.min_y;
    if entity.body.position[1] < f64::from(min_y - BELOW_WORLD) {
        entity.removed = true;
        effects.push(Effect::Discard);
        return None;
    }
    entity.compute_speed();
    if around.experimental {
        super::new_track::tick(entity, around, effects);
        return None;
    }
    let resume = Resume { old_position: entity.body.position, old_y_rot: entity.body.rotation[0] };
    if let Some(cart) = state_mut(entity) {
        cart.teleported = false;
    }
    let gravity = gravity(entity);
    if gravity != 0.0 {
        entity.body.delta[1] += -gravity;
    }
    let level = &around.world.levels[around.level];
    let pos = rail_or_below(level, entity.body.position);
    let rail = level.block(pos);
    let on_rails = is_rail(rail);
    if let Some(cart) = state_mut(entity) {
        cart.on_rails = on_rails;
    }
    if on_rails {
        move_along_track(entity, around, pos, effects);
        if rail.block().name() == ACTIVATOR_RAIL {
            let before = effects.len();
            activate(entity, crate::world::interaction::is_true(rail, POWERED), around, effects);
            if effects[before..].iter().any(|effect| matches!(effect, Effect::CartCommand(_))) {
                return Some(resume);
            }
        }
    } else {
        come_off_track(entity, around, max_speed(entity), effects);
    }
    self::resume(entity, around.world, around.level, resume, effects);
    None
}

pub fn resume(entity: &mut Entity, world: &World, level: usize, resume: Resume, effects: &mut Vec<Effect>) {
    entity.apply_point_block_effects(world, level, effects);
    let teleported = state_mut(entity).is_some_and(|cart| std::mem::take(&mut cart.teleported));
    let (old_position, old_y_rot) = if teleported { (entity.body.position, entity.body.rotation[0]) } else { (resume.old_position, resume.old_y_rot) };
    turn(entity, old_position, old_y_rot);
}

pub fn finish_tick(entity: &mut Entity, world: &World, level: usize, effects: &mut Vec<Effect>) {
    entity.update_fluid_interaction(&world.levels[level], effects);
    if entity.in_lava() {
        burn_in_lava(entity, world, effects);
    }
    entity.first_tick = false;
    burn_fuel(entity);
    tick_fuse(entity, world.rules.boolean(TNT_EXPLODES), effects);
}

fn move_along_track(entity: &mut Entity, around: &CartAround, pos: [i32; 3], effects: &mut Vec<Effect>) {
    let level = &around.world.levels[around.level];
    entity.body.reset_fall();
    let track = Track { level, pos, in_water: entity.in_water(), ridden: !entity.passengers.is_empty(), rider: Rider { intent: around.rider } };
    let position = entity.body.position;
    let aligned = align(&track, position, entity.body.delta, max_speed(entity));
    entity.body.delta = aligned.delta;
    entity.body.set_position(aligned.start);
    move_cart(entity, around, aligned.step, effects);
    let [x, y, z] = entity.body.position;
    let rise = exit_height(pos, aligned.exits, entity.body.position);
    if rise != 0 {
        entity.body.set_position([x, y + f64::from(rise), z]);
    }
    entity.body.delta = slowdown(entity, false);
    if let (Some(new_rail), Some(old_rail)) = (rail_position(level, entity.body.position), aligned.old_rail) {
        entity.body.delta = slope_speed(entity.body.delta, old_rail, new_rail);
        let [x, _, z] = entity.body.position;
        entity.body.set_position([x, new_rail[1], z]);
    }
    entity.body.delta = turn_at_border(entity.body.delta, pos, entity.body.position);
    if aligned.power == Some(true) {
        entity.body.delta = boost(level, pos, aligned.shape, entity.body.delta);
    }
}

pub(super) fn come_off_track(entity: &mut Entity, around: &CartAround, max: f64, effects: &mut Vec<Effect>) {
    let [x, y, z] = entity.body.delta;
    entity.body.delta = [x.java_clamp(-max, max), y, z.java_clamp(-max, max)];
    if entity.body.on_ground {
        entity.body.delta = entity.body.delta.map(|axis| axis * GROUND_SCALE);
    }
    let delta = entity.body.delta;
    move_cart(entity, around, delta, effects);
    if !entity.body.on_ground {
        entity.body.delta = entity.body.delta.map(|axis| axis * f64::from(AIR_DRAG));
    }
}

pub(super) fn move_cart(entity: &mut Entity, around: &CartAround, delta: [f64; 3], effects: &mut Vec<Effect>) {
    let old_position = entity.body.position;
    move_once(entity, around, delta);
    if around.experimental {
        let to = [0, 1, 2].map(|axis| old_position[axis] + delta[axis]);
        if push_and_pickup(entity, &mut around.contacts.borrow_mut(), (around.world, around.level), effects) {
            let rest = [0, 1, 2].map(|axis| to[axis] - entity.body.position[axis]);
            move_once(entity, around, rest);
        }
        return;
    }
    entity.apply_point_block_effects(around.world, around.level, effects);
    let place = Place { world: around.world, level: around.level, size: entity.size() };
    let pos = entity.body.landing_pos(&place);
    let multiplier = entity.wetness.contact.fall_distance_multiplier();
    let movement_y = entity.body.position[1] - old_position[1];
    if let Some(landing) = entity.body.accumulate_fall(movement_y, multiplier, pos) {
        land(entity, (around.world, around.level), around.tnt_explodes, &landing, effects);
    }
}

fn move_once(entity: &mut Entity, around: &CartAround, delta: [f64; 3]) {
    let place = Place { world: around.world, level: around.level, size: entity.size() };
    let jump_threshold = entity.fluid_jump_threshold();
    let rails = super::ignored_by_rails(entity, &around.world.levels[around.level], around.experimental);
    let physique = physique(entity, rails).immersed(entity.wetness.immersion(jump_threshold), Default::default());
    entity.body.move_by(&place, &physique, delta);
}

pub fn land(entity: &mut Entity, (world, level): (&World, usize), tnt_explodes: bool, landing: &Landing, effects: &mut Vec<Effect>) {
    let block = world.block_state(level, landing.pos);
    if let Some(impact) = fall_on_inert(entity, block, landing.distance, effects) {
        fall_blast(entity, impact.distance, tnt_explodes, effects);
        fall_to_passengers(entity, impact, effects);
    }
    hit_ground(entity, world, level, block, effects);
}

fn max_speed(entity: &Entity) -> f64 {
    scaled_speed(entity, if entity.in_water() { WATER_SPEED } else { LAND_SPEED })
}

pub(super) fn scaled_speed(entity: &Entity, base: f64) -> f64 {
    match state(entity).map(|cart| cart.kind) {
        Some(CartKind::Furnace) if entity.in_water() => base * FURNACE_WATER_SCALE,
        Some(CartKind::Furnace) => base * FURNACE_LAND_SCALE,
        _ => base,
    }
}

pub(super) fn slowdown(entity: &mut Entity, experimental: bool) -> [f64; 3] {
    let delta = entity.body.delta;
    let in_water = entity.in_water();
    let ridden = !entity.passengers.is_empty();
    let Some(cart) = state_mut(entity) else {
        return delta;
    };
    match cart.kind {
        CartKind::Chest | CartKind::Hopper => container_slowdown(cart.cargo.as_deref(), in_water, delta),
        CartKind::Furnace => {
            let pushed = furnace_slowdown(&mut cart.push, in_water, delta);
            natural_slowdown(ridden, experimental, in_water, pushed)
        }
        _ => natural_slowdown(ridden, experimental, in_water, delta),
    }
}

fn natural_slowdown(ridden: bool, experimental: bool, in_water: bool, [x, y, z]: [f64; 3]) -> [f64; 3] {
    let factor = match (ridden, experimental) {
        (true, _) => RIDDEN_SLOWDOWN,
        (false, false) => EMPTY_SLOWDOWN,
        (false, true) => NEW_EMPTY_SLOWDOWN,
    };
    let slowed = [x * factor, y * 0.0, z * factor];
    if in_water { slowed.map(|axis| axis * f64::from(WATER_SLOWDOWN)) } else { slowed }
}

fn furnace_slowdown(push: &mut [f64; 3], in_water: bool, delta: [f64; 3]) -> [f64; 3] {
    let length_squared = |vector: [f64; 3]| vector.iter().map(|axis| axis * axis).sum::<f64>();
    let horizontal = |vector: [f64; 3]| vector[0] * vector[0] + vector[2] * vector[2];
    if length_squared(*push) <= FURNACE_PUSH_EPSILON {
        return [delta[0] * FURNACE_COASTING, delta[1] * 0.0, delta[2] * FURNACE_COASTING];
    }
    if horizontal(*push) > PUSH_CHECK && horizontal(delta) > MOVEMENT_CHECK {
        let along = push.iter().zip(delta).map(|(a, b)| a * b).sum::<f64>() / length_squared(delta);
        let projected = delta.map(|axis| axis * along);
        let length = length_squared(projected).sqrt();
        let unit = if length < f64::from(1.0e-5_f32) { [0.0; 3] } else { projected.map(|axis| axis / length) };
        let size = length_squared(*push).sqrt();
        *push = unit.map(|axis| axis * size);
    }
    let pushed = [delta[0] * FURNACE_PUSHED + push[0], delta[1] * 0.0 + push[1], delta[2] * FURNACE_PUSHED + push[2]];
    if in_water { pushed.map(|axis| axis * FURNACE_WATER) } else { pushed }
}

fn container_slowdown(cargo: Option<&vehicle::Cargo>, in_water: bool, [x, y, z]: [f64; 3]) -> [f64; 3] {
    let mut keep = CONTAINER_KEEP;
    if let Some(cargo) = cargo.filter(|cargo| cargo.loot.is_none()) {
        let emptiness = MAX_SIGNAL - container_signal(&[&cargo.items]);
        keep += emptiness as f32 * EMPTINESS_STEP;
    }
    if in_water {
        keep *= WATER_SLOWDOWN;
    }
    let keep = f64::from(keep);
    [x * keep, y * 0.0, z * keep]
}

fn turn(entity: &mut Entity, old_position: [f64; 3], old_y_rot: f32) {
    let flipped = state(entity).is_some_and(|cart| cart.flipped);
    entity.body.rotation[1] = 0.0;
    let (dx, dz) = (old_position[0] - entity.body.position[0], old_position[2] - entity.body.position[2]);
    if dx * dx + dz * dz > TURN_THRESHOLD {
        entity.body.rotation[0] = mth::rad_to_deg_double_pi(mth::atan2(dz, dx)) as f32;
        if flipped {
            entity.body.rotation[0] += HALF_TURN;
        }
    }
    let difference = mth::wrap_degrees(entity.body.rotation[0] - old_y_rot);
    if difference < -FLIP_ANGLE || difference >= FLIP_ANGLE {
        entity.body.rotation[0] += HALF_TURN;
        if let Some(cart) = state_mut(entity) {
            cart.flipped = !cart.flipped;
        }
    }
    entity.body.rotation[1] %= FULL_TURN;
    entity.body.rotation[0] %= FULL_TURN;
}

fn burn_in_lava(entity: &mut Entity, world: &World, effects: &mut Vec<Effect>) {
    if entity.fire_immune() {
        entity.body.fall_distance *= LAVA_FALL_DAMPING;
        return;
    }
    if entity.fire_ticks < LAVA_IGNITE_TICKS {
        entity.fire_ticks = LAVA_IGNITE_TICKS;
    }
    entity.data.set(crate::game::entities::data::TICKS_FROZEN, calcite_protocol::play::EntityValue::Int(0));
    let hurt = vehicle::hurt(entity, &DamageSource::of(LAVA.get()), LAVA_DAMAGE, &vehicle::VehicleHurt::of(&world.rules), effects);
    if hurt && !entity.silent() {
        let pitch = BURN_PITCH + entity.random.next_float() * BURN_SPREAD;
        let sound = Footstep { sound: sound_id(BURN_SOUND).into(), volume: BURN_VOLUME, pitch, position: entity.body.position };
        effects.push(Effect::Sound(sound, NEUTRAL));
    }
    entity.body.fall_distance *= LAVA_FALL_DAMPING;
}
