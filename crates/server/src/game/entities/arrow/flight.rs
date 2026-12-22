use calcite_physics::{Aabb, BlockHitResult, CollidingEntity, CollisionContext, block_collision_shape};
use calcite_random::RandomSource;

use super::{ARROW_HIT, ArrowKind, PIERCE_LEVEL, Pickup, in_ground, set_crit, set_in_ground, state};
use crate::game::entities::{block_landed, shot};
use crate::game::enchanted_hits::{BlockStrike, clamped_within};
use crate::game::entities::Entity;
use crate::game::entities::data::{ON_FIRE_FLAG, SILENT};
use crate::game::entities::projectile::{Airspace, Candidate, Party, PathHit, block_impact, clip_including_border, deflect_back, hits_on_path, left_party, margin, nearest_hit, turned};
use crate::game::entities::tick::Effect;
use crate::game::portal_process::inside_this_tick;
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;
use crate::physics::{Fluids, Movement, no_collision_in};
use crate::world::Level;
use calcite_protocol::play::EntityValue;

pub const GRAVITY: f64 = 0.05;
const AIR_DRAG: f32 = 0.99;
const DESPAWN_LIFE: i32 = 1200;
const SHAKE: i32 = 7;
const FALL_CHECK: f64 = 0.06;
const FALL_SCATTER: f32 = 0.2;
const STICK_BACK: f32 = 0.05;
const SEARCH_REACH: f64 = 1.0;
const BORDER_BOUNCE: f64 = 0.2;
const HIT_PITCH: f32 = 1.2;
const HIT_PITCH_SPREAD: f32 = 0.2;
const HIT_PITCH_BASE: f32 = 0.9;
const NEUTRAL: i32 = 6;

pub enum Flight<T> {
    Lodged,
    Flew,
    Struck(Vec<PathHit<T>>, Box<BlockHitResult>),
    Portal(Option<Vec<PathHit<T>>>, Box<BlockHitResult>),
}

fn collision_context(entity: &Entity) -> CollisionContext {
    let colliding = CollidingEntity {
        fall_distance: entity.body.fall_distance,
        ..CollidingEntity::new()
    };
    CollisionContext::of(colliding, false, entity.body.position[1], None)
}

fn lodged(entity: &Entity, level: &Level) -> bool {
    let pos = entity.body.block_position();
    let block = level.block(pos);
    if block.is_air() {
        return false;
    }
    let offset = pos.map(f64::from);
    block_collision_shape(block, level, pos).boxes().any(|area| area.moved(offset).contains(entity.body.position))
}

fn should_fall(entity: &Entity, level: &Level) -> bool {
    let point = entity.body.position;
    in_ground(&entity.data) && no_collision_in(level, Aabb::new(point, point).inflate([FALL_CHECK; 3]), Fluids::Pass)
}

pub fn fall_if_loose(entity: &mut Entity, level: &Level) {
    if should_fall(entity, level) {
        start_falling(entity);
    }
}

fn start_falling(entity: &mut Entity) {
    set_in_ground(&mut entity.data, false);
    let scatter = [0; 3].map(|_| f64::from(entity.random.next_float() * FALL_SCATTER));
    entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * scatter[axis]);
    state(entity).life = 0;
}

fn returns_home(entity: &Entity) -> bool {
    let arrow = super::state_of(entity);
    arrow.kind == ArrowKind::Trident && arrow.pickup == Pickup::Allowed && super::loyalty(&entity.data) > 0
}

pub fn hit_sound(entity: &mut Entity, name: &str, effects: &mut Vec<Effect>) {
    let pitch = HIT_PITCH / (entity.random.next_float() * HIT_PITCH_SPREAD + HIT_PITCH_BASE);
    if !entity.data.boolean(SILENT) {
        effects.push(Effect::Sound(Footstep { sound: sound_id(name).into(), volume: 1.0, pitch, position: entity.body.position }, NEUTRAL));
    }
}

fn tick_in_ground(entity: &mut Entity, level: &Level, block_changed: bool, effects: &mut Vec<Effect>) {
    if block_changed && should_fall(entity, level) {
        start_falling(entity);
    } else if !returns_home(entity) {
        let arrow = state(entity);
        arrow.life += 1;
        if arrow.life >= DESPAWN_LIFE {
            entity.removed = true;
            effects.push(Effect::Discard);
        }
    }
    state(entity).in_ground_time += 1;
}

fn stick(entity: &mut Entity, hit: &BlockHitResult, level: &Level, effects: &mut Vec<Effect>) {
    effects.push(block_impact(entity, hit));
    state(entity).last_state = Some(level.block(hit.pos));
    let arrow = state(entity);
    let weapon = if arrow.kind == ArrowKind::Trident { Some(arrow.item.clone()) } else { arrow.weapon.clone() };
    let owner = arrow.owner;
    if let Some(weapon) = weapon {
        let position = clamped_within(hit.pos, hit.location);
        effects.push(Effect::HitBlock(Box::new(BlockStrike { weapon, position, owner })));
    }
    let back = entity.body.delta.map(|axis| if axis == 0.0 { 0.0 } else { axis.signum() * f64::from(STICK_BACK) });
    entity.body.position = [0, 1, 2].map(|axis| entity.body.position[axis] - back[axis]);
    entity.body.delta = [0.0; 3];
    let sound = std::mem::replace(&mut state(entity).hit_sound, ARROW_HIT.to_owned());
    hit_sound(entity, &sound, effects);
    set_in_ground(&mut entity.data, true);
    state(entity).shake = SHAKE;
    set_crit(&mut entity.data, false);
    entity.data.set(PIERCE_LEVEL, EntityValue::Byte(0));
    state(entity).pierced.clear();
    state(entity).pierced_and_killed.clear();
}

pub fn tick<A: Airspace>(
    entity: &mut Entity,
    airspace: &A,
    owner: Option<&Party<A::Target>>,
    pierced: &[A::Target],
    effects: &mut Vec<Effect>,
) -> Flight<A::Target> {
    let level = airspace.level();
    let physics = !entity.no_physics;
    let movement = entity.body.delta;
    let block = level.block(entity.body.block_position());
    if physics && lodged(entity, level) {
        entity.body.delta = [0.0; 3];
        set_in_ground(&mut entity.data, true);
    }
    let arrow = state(entity);
    arrow.shake = (arrow.shake - 1).max(0);
    if entity.in_water() || entity.in_rain(level) {
        entity.fire_ticks = entity.fire_ticks.min(0);
    }
    if in_ground(&entity.data) && physics {
        let changed = state(entity).last_state != Some(block);
        tick_in_ground(entity, level, changed, effects);
        if !entity.removed
            && let Some((world, index)) = airspace.world()
        {
            let position = entity.body.position;
            entity.apply_block_effects(world, index, position, effects);
        }
        let burning = entity.fire_ticks > 0;
        entity.data.set_flag(ON_FIRE_FLAG, burning);
        return Flight::Lodged;
    }
    state(entity).in_ground_time = 0;
    let original = entity.body.position;
    if entity.in_water() {
        let inertia = f64::from(state(entity).kind.water_inertia());
        entity.body.delta = entity.body.delta.map(|axis| axis * inertia);
    }
    let heading = if physics { movement } else { movement.map(|axis| -axis) };
    let [y_rot, _] = turned(entity.body.rotation, heading);
    let [_, x_rot] = turned(entity.body.rotation, movement);
    entity.body.rotation = [y_rot, x_rot];
    let arrow = state(entity);
    if !arrow.left_owner {
        let left = left_party(owner, &entity.bounding_box(), entity.body.delta);
        state(entity).left_owner = left;
    }
    let to = [0, 1, 2].map(|axis| original[axis] + movement[axis]);
    if !physics {
        entity.body.position = to;
        if let Some((world, index)) = airspace.world() {
            entity.apply_block_effects(world, index, original, effects);
        }
        return Flight::Flew;
    }
    let context = collision_context(entity);
    let block_hit = clip_including_border(level, original, to, &context);
    step(entity, airspace, owner, pierced, block_hit, effects)
}

pub fn step<A: Airspace>(
    entity: &mut Entity,
    airspace: &A,
    owner: Option<&Party<A::Target>>,
    pierced: &[A::Target],
    block_hit: BlockHitResult,
    effects: &mut Vec<Effect>,
) -> Flight<A::Target> {
    let level = airspace.level();
    let context = collision_context(entity);
    let from = entity.body.position;
    let left_owner = state(entity).left_owner;
    let owner_root = owner.map(|party| party.root);
    let can_hit = |candidate: &Candidate<A::Target>| {
        (left_owner || owner_root.is_none_or(|root| root != candidate.root)) && !pierced.contains(&candidate.struck.target)
    };
    let search = entity.bounding_box().expand_towards(entity.body.delta).inflate([SEARCH_REACH; 3]);
    let path = (from, block_hit.location);
    let (kind, dealt_damage) = (state(entity).kind, state(entity).dealt_damage);
    let mut hits = match kind {
        ArrowKind::Trident if dealt_damage => Vec::new(),
        ArrowKind::Trident => nearest_hit(airspace, path, &search, margin(entity.tick_count), can_hit).into_iter().collect(),
        _ => hits_on_path(airspace, path, &search, margin(entity.tick_count), &context, false, can_hit),
    };
    let distance = |hit: &PathHit<A::Target>| {
        let [x, y, z] = [0, 1, 2].map(|axis| hit.position[axis] - from[axis]);
        x * x + y * y + z * z
    };
    hits.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    if let Some(first) = hits.first() {
        entity.body.position = first.location;
        effects_along(entity, airspace, from, effects);
        if entity.removed {
            return Flight::Flew;
        }
        if inside_this_tick(&entity.portal) {
            return Flight::Portal(Some(hits), Box::new(block_hit));
        }
        return Flight::Struck(hits, Box::new(block_hit));
    }
    entity.body.position = block_hit.location;
    effects_along(entity, airspace, from, effects);
    if entity.removed {
        return Flight::Flew;
    }
    if inside_this_tick(&entity.portal) {
        return Flight::Portal(None, Box::new(block_hit));
    }
    hit_block(entity, &block_hit, level, effects);
    Flight::Flew
}

pub fn hit_block(entity: &mut Entity, block_hit: &BlockHitResult, level: &Level, effects: &mut Vec<Effect>) {
    if block_hit.world_border {
        deflect_back(entity, [BORDER_BOUNCE; 3]);
        entity.body.needs_sync = true;
    } else if !block_hit.miss && !level.block(block_hit.pos).is_air() {
        stick(entity, block_hit, level, effects);
        effects.push(block_landed(entity, block_hit.pos, level));
        entity.body.needs_sync = true;
    }
}

fn effects_along<A: Airspace>(entity: &mut Entity, airspace: &A, from: [f64; 3], effects: &mut Vec<Effect>) {
    if let Some((world, level)) = airspace.world() {
        let movement = Movement { from, to: entity.body.position, original: None };
        entity.apply_block_effects_along((world, level), from, movement, effects);
    }
}

pub fn finish_tick(entity: &mut Entity, level: &Level, effects: &mut Vec<Effect>) {
    if !entity.in_water() {
        entity.body.delta = entity.body.delta.map(|axis| axis * f64::from(AIR_DRAG));
    }
    if !entity.no_physics && !in_ground(&entity.data) {
        entity.apply_gravity(entity.gravity(GRAVITY));
    }
    if !state(entity).has_been_shot {
        let owner = state(entity).owner;
        effects.push(shot(entity, owner));
    }
    state(entity).has_been_shot = true;
    entity.base_tick(level, effects);
}
