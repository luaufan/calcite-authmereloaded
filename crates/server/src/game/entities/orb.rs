use calcite_protocol::play::EntityValue;
use std::cell::Cell;

use calcite_data::entity_type_id;
use calcite_random::{LegacyRandom, RandomSource};

use super::{Entities, create_entity};
use super::data::SynchedData;
use super::load_codecs::positive_int;
use crate::game::value_input::Input;
use super::entity::{Behavior, Entity};
use super::tick::Effect;
use crate::game::play::body::Place;
use crate::game::shared::next_id;
use crate::game::entity_collisions::no_hard_collision;
use crate::messages::ConnectionId;
use crate::physics::{Aabb, Fluids, free_position, length_squared, no_collision, no_collision_in};
use calcite_physics::{CollidingEntity, CollisionContext};
use crate::world::tnt::Primed;
use crate::world::{Level, World};

pub const VALUE: u8 = 8;
const GRAVITY: f64 = 0.03;
const WATER_DRAG: f64 = 0.99_f32 as f64;
const WATER_LIFT: f64 = 5.0e-4_f32 as f64;
const WATER_TOP_SPEED: f64 = 0.06_f32 as f64;
const LAVA_SPREAD: f32 = 0.2;
const LAVA_LIFT: f64 = 0.2_f32 as f64;
const AIR_DRAG: f32 = 0.98;
const MOVEMENT_OFFSET: f32 = 0.999_999;
const MERGE_PERIOD: i32 = 20;
const MERGE_PHASE: i32 = 1;
const MERGE_REACH: [f64; 3] = [0.5; 3];
const MERGE_GROUPS: i32 = 40;
const FOLLOW_RANGE: f64 = 8.0;
const PULL: f64 = 0.1;
const NORMALIZE_EPSILON: f64 = 1.0e-5;
const BOUNCE: f64 = 0.4;
const LIFETIME: i32 = 6000;
const DEFAULT_HEALTH: i32 = 5;
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const PRIMED_TNT: &str = "minecraft:tnt";
const AWARD_REACH: f64 = 0.5;
const ORB_VALUES: [i32; 10] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3];
const FULL_TURN_DEGREES: f32 = 360.0;
const SPREAD: f64 = 0.2;
const PUSH: f64 = 2.0;
const SHORT_VECTOR: f32 = 1.0e-5;

pub struct OrbState {
    pub age: i32,
    pub health: i32,
    pub count: i32,
    pub value: i32,
    following: Option<Presence>,
}

#[derive(Clone, Copy)]
pub struct Presence {
    pub id: ConnectionId,
    pub life: u32,
    pub level: usize,
    pub position: [f64; 3],
    pub eye_height: f32,
    pub spectator: bool,
    pub alive: bool,
}

impl OrbState {
    pub fn new() -> (OrbState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::Int(0));
        let state = OrbState {
            age: 0,
            health: DEFAULT_HEALTH,
            count: 1,
            value: 0,
            following: None,
        };
        (state, data)
    }

    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) {
        self.health = i32::from(input.short_or("Health", DEFAULT_HEALTH as i16));
        self.age = i32::from(input.short_or("Age", 0));
        self.value = i32::from(input.short_or("Value", 0));
        data.set(VALUE, EntityValue::Int(self.value));
        self.count = input.read("Count", positive_int).unwrap_or(1);
    }
}

pub fn orb_value(amount: i32) -> i32 {
    ORB_VALUES.into_iter().find(|value| amount >= *value).unwrap_or(1)
}

fn normalized(vector: [f64; 3]) -> [f64; 3] {
    let length = length_squared(vector).sqrt();
    if length < f64::from(SHORT_VECTOR) { [0.0; 3] } else { vector.map(|axis| axis / length) }
}

fn place_orb(entity: &mut Entity, position: [f64; 3], toward: [f64; 3], value: i32) {
    entity.body.position = position;
    entity.body.rotation[0] = entity.random.next_float() * FULL_TURN_DEGREES;
    let mut spread = |center: f64| (entity.random.next_double() * SPREAD - center) * PUSH;
    let x = spread(SPREAD / 2.0);
    let y = spread(0.0);
    let z = spread(SPREAD / 2.0);
    let mut motion = [x, y, z];
    let along: f64 = (0..3).map(|axis| toward[axis] * motion[axis]).sum();
    if length_squared(toward) > 0.0 && along < 0.0 {
        motion = motion.map(|axis| -axis);
    }
    let area = entity.bounding_box();
    let size = (0..3).map(|axis| area.max[axis] - area.min[axis]).sum::<f64>() / 3.0;
    let offset = normalized(toward).map(|axis| axis * (size * 0.5));
    entity.body.position = [0, 1, 2].map(|axis| position[axis] + offset[axis]);
    entity.body.delta = motion;
    state_mut(entity).value = value;
    entity.data.set(VALUE, EntityValue::Int(value));
}

pub fn unstick_orb(entity: &mut Entity, level: &Level, store: &Entities) {
    let size = entity.size();
    let area = entity.body.area(size);
    if no_collision_in(level, area, Fluids::Pass) && no_hard_collision(store, &area, None) {
        return;
    }
    let reach = (0..3).map(|axis| area.max[axis] - area.min[axis]).sum::<f64>() / 3.0;
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    let [x, y, z] = entity.body.position;
    let center = [x, y + height / 2.0, z];
    let allowed = Aabb::new(center.map(|axis| axis - reach / 2.0), center.map(|axis| axis + reach / 2.0));
    let context = CollisionContext::of(CollidingEntity::new(), false, y, None);
    if let Some([x, y, z]) = free_position(level, &context, &allowed, center, [width, height, width]) {
        entity.body.position = [x, y - height / 2.0, z];
    }
}

fn orb_free(world: &World, level: usize, store: &Entities, area: Aabb) -> bool {
    no_collision(world, level, area, Fluids::Pass) && no_hard_collision(store, &area, None)
}

fn state(entity: &Entity) -> Option<&OrbState> {
    match &entity.behavior {
        Behavior::Orb(orb) => Some(orb),
        _ => None,
    }
}

fn state_mut(entity: &mut Entity) -> &mut OrbState {
    match &mut entity.behavior {
        Behavior::Orb(orb) => orb,
        _ => unreachable!("only orbs tick as orbs"),
    }
}

fn can_merge(other: &Entity, id: i32, value: i32) -> bool {
    state(other).is_some_and(|orb| !other.removed && (other.id - id) % MERGE_GROUPS == 0 && orb.value == value)
}

pub(super) fn merge_into_existing(store: &mut Entities, center: [f64; 3], value: i32, group: i32) -> bool {
    let area = Aabb::new(center.map(|axis| axis - AWARD_REACH), center.map(|axis| axis + AWARD_REACH));
    let found = store
        .search(&area)
        .into_iter()
        .find(|id| store.get(*id).is_some_and(|other| can_merge(other, group, value)));
    let Some(entity) = found.and_then(|id| store.get_mut(id)) else {
        return false;
    };
    let orb = state_mut(entity);
    orb.count += 1;
    orb.age = 0;
    true
}

pub struct OrbAwards<'a> {
    pub store: &'a mut Entities,
    pub ids: &'a Cell<i32>,
    pub spawned: Vec<i32>,
}

fn orb_values(mut amount: i32) -> impl Iterator<Item = i32> {
    std::iter::from_fn(move || {
        (amount > 0).then(|| {
            let value = orb_value(amount);
            amount -= value;
            value
        })
    })
}

impl OrbAwards<'_> {
    fn new_orb(&mut self, group: i32, position: [f64; 3], toward: [f64; 3], value: i32) -> Option<Entity> {
        if merge_into_existing(self.store, position, value, group) {
            return None;
        }
        let kind = entity_type_id(EXPERIENCE_ORB).expect("vanilla has experience orbs");
        Some(awarded(next_id(self.ids), kind, position, toward, value))
    }

    fn keep(&mut self, orb: Entity) {
        self.spawned.push(orb.id);
        self.store.insert(orb);
    }

    pub fn keep_primed(&mut self, primed: &Primed) {
        let kind = entity_type_id(PRIMED_TNT).expect("vanilla has primed tnt");
        if let Some(mut entity) = create_entity(kind, next_id(self.ids)) {
            super::tnt::prime(&mut entity, primed);
            self.keep(entity);
        }
    }

    pub fn award(&mut self, random: &mut LegacyRandom, level: &Level, position: [f64; 3], amount: i32) {
        for value in orb_values(amount) {
            let group = RandomSource::next_int_bounded(random, MERGE_GROUPS);
            if let Some(mut orb) = self.new_orb(group, position, [0.0; 3], value) {
                unstick_orb(&mut orb, level, self.store);
                self.keep(orb);
            }
        }
    }

    pub fn award_toward(&mut self, world: &mut World, level: usize, (position, toward): ([f64; 3], [f64; 3]), amount: i32) {
        for value in orb_values(amount) {
            let group = world.levels[level].random.next_int_bounded(MERGE_GROUPS);
            if let Some(mut orb) = self.new_orb(group, position, toward, value) {
                unstick_orb(&mut orb, &world.levels[level], self.store);
                self.keep(orb);
            }
        }
    }
}

pub fn awarded(id: i32, kind: usize, position: [f64; 3], toward: [f64; 3], value: i32) -> Entity {
    let (orb, data) = OrbState::new();
    let mut entity = Entity::new(id, kind, Behavior::Orb(orb), data);
    place_orb(&mut entity, position, toward, value);
    entity
}

pub fn scan_for_merges(entity: &mut Entity, store: &mut Entities) -> Vec<i32> {
    let mut discarded = Vec::new();
    if entity.tick_count % MERGE_PERIOD != MERGE_PHASE {
        return discarded;
    }
    let value = state_mut(entity).value;
    let area = entity.body.area(entity.size()).inflate(MERGE_REACH);
    for id in store.search(&area) {
        let Some(other) = store.get_mut(id) else {
            continue;
        };
        if !can_merge(other, entity.id, value) {
            continue;
        }
        other.removed = true;
        let (count, age) = state(other).map_or((0, 0), |orb| (orb.count, orb.age));
        let orb = state_mut(entity);
        orb.count += count;
        orb.age = orb.age.min(age);
        discarded.push(id);
    }
    discarded
}

pub fn tick(entity: &mut Entity, store: &mut Entities, world: &World, level: usize, players: &[Presence], effects: &mut Vec<Effect>) -> Vec<i32> {
    entity.base_tick(&world.levels[level], effects);
    let old_position = entity.body.position;
    let size = entity.size();
    let place = Place { world, level, size };
    let colliding = !orb_free(world, level, store, entity.body.area(size));
    let gravity = entity.gravity(GRAVITY);
    if entity.eye_in_water() {
        let [x, y, z] = entity.body.delta;
        entity.body.delta = [x * WATER_DRAG, (y + WATER_LIFT).min(WATER_TOP_SPEED), z * WATER_DRAG];
    } else if !colliding {
        entity.apply_gravity(gravity);
    }
    if world.levels[level].fluid(entity.body.block_position()).kind().is_lava() {
        let mut random = LegacyRandom::new((entity.uuid as u64 as i64) ^ world.levels[level].game_time());
        let mut spread = || f64::from((random.next_float() - random.next_float()) * LAVA_SPREAD);
        let x = spread();
        let z = spread();
        entity.body.delta = [x, LAVA_LIFT, z];
        entity.body.needs_sync = true;
    }
    let discarded = scan_for_merges(entity, store);
    follow(entity, level, players);
    if state_mut(entity).following.is_none() && colliding {
        let ahead = entity.body.area(size).moved(entity.body.delta);
        if !orb_free(world, level, store, ahead) {
            let area = entity.body.area(size);
            let [x, _, z] = entity.body.position;
            super::motion::move_towards_closest_space(entity, world, level, [x, (area.min[1] + area.max[1]) / 2.0, z]);
            entity.body.needs_sync = true;
        }
    }
    let fall_speed = entity.body.delta[1];
    let physique = physique(entity);
    let delta = entity.body.delta;
    entity.body.move_by(&place, &physique, delta);
    entity.apply_block_effects(world, level, old_position, effects);
    let mut friction = AIR_DRAG;
    if entity.body.on_ground {
        let below = entity.body.on_pos_below(&place, MOVEMENT_OFFSET);
        friction *= world.block_state(level, below).friction();
    }
    entity.body.delta = entity.body.delta.map(|value| value * f64::from(friction));
    if entity.body.vertical_collision_below && fall_speed < -gravity {
        entity.body.delta[1] = -fall_speed * BOUNCE;
    }
    let orb = state_mut(entity);
    orb.age += 1;
    if orb.age >= LIFETIME {
        entity.removed = true;
    }
    discarded
}

fn follow(entity: &mut Entity, level: usize, players: &[Presence]) {
    let position = entity.body.position;
    let distance = |player: &Presence| length_squared([0, 1, 2].map(|axis| player.position[axis] - position[axis]));
    let mut following = state_mut(entity).following.and_then(|stale| players.iter().find(|player| player.id == stale.id && player.life == stale.life).copied());
    let keep = following.is_some_and(|player| !player.spectator && distance(&player) <= FOLLOW_RANGE * FOLLOW_RANGE);
    if !keep {
        let mut nearest: Option<(&Presence, f64)> = None;
        for player in players.iter().filter(|player| player.level == level && !player.spectator) {
            let squared = distance(player);
            if squared < FOLLOW_RANGE * FOLLOW_RANGE && nearest.is_none_or(|(_, best)| squared < best) {
                nearest = Some((player, squared));
            }
        }
        following = nearest.filter(|(player, _)| player.alive).map(|(player, _)| *player);
    }
    state_mut(entity).following = following;
    let Some(player) = following else {
        return;
    };
    let offset = [
        player.position[0] - position[0],
        player.position[1] + f64::from(player.eye_height) / 2.0 - position[1],
        player.position[2] - position[2],
    ];
    let length = length_squared(offset).sqrt();
    let power = 1.0 - length / FOLLOW_RANGE;
    let pull = power * power * PULL;
    let direction = if length < NORMALIZE_EPSILON { [0.0; 3] } else { offset.map(|value| value / length) };
    for (value, direction) in entity.body.delta.iter_mut().zip(direction) {
        *value += direction * pull;
    }
}

pub fn physique(entity: &Entity) -> crate::game::play::body::Physique {
    super::landing::inert_physique(entity, GRAVITY, MOVEMENT_OFFSET)
}
