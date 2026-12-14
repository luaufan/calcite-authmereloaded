use calcite_data::GameEvent;
use calcite_data::data_serializers::OPTIONAL_UNSIGNED_INT;
use calcite_data::entity_data_ids::{
    FIREWORK_ROCKET_ENTITY_DATA_ATTACHED_TO_TARGET, FIREWORK_ROCKET_ENTITY_DATA_ID_FIREWORKS_ITEM, FIREWORK_ROCKET_ENTITY_DATA_SHOT_AT_ANGLE,
};
use calcite_items::ItemStack;
use calcite_nbt::Tag;
use calcite_physics::HitResult;
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use super::flight::{self, Airspace, Candidate, Party};
use super::throws::rocket;
use super::{ProjectileState, collision_context, state};
use crate::game::entities::{Entity, Member, projectile_land, shot};
use crate::game::entities::data::SynchedData;
use crate::game::entities::item::encoded;
use crate::game::entities::tick::Effect;
use crate::game::value_input::Input;
use crate::game::play::body::{Footstep, Place, view_vector};
use crate::messages::ConnectionId;
use crate::game::sounds::sound_id;
use crate::physics::Aabb;
use crate::world::World;

pub const ITEM: u8 = FIREWORK_ROCKET_ENTITY_DATA_ID_FIREWORKS_ITEM;
const SHOT_AT_ANGLE: u8 = FIREWORK_ROCKET_ENTITY_DATA_SHOT_AT_ANGLE;
const ATTACHED: u8 = FIREWORK_ROCKET_ENTITY_DATA_ATTACHED_TO_TARGET;
const WOBBLE: f64 = 0.002297;
const RISE: f64 = 0.05;
const ACCELERATION: f64 = 1.15;
const STUCK_ACCELERATION: f64 = 1.0;
const LIFT: f64 = 0.04;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const EXPLODE_EVENT: u8 = 17;
const EXPLODE: &str = "minecraft:explode";
const LAUNCH_SOUND: &str = "minecraft:entity.firework_rocket.launch";
const AMBIENT: i32 = 8;
const ROCKET: &str = "minecraft:firework_rocket";

#[derive(Default)]
pub struct Rocket {
    pub life: i32,
    pub lifetime: i32,
    pub attached: Option<i32>,
}

pub struct Carrier {
    pub connection: ConnectionId,
    pub position: [f64; 3],
    pub delta: [f64; 3],
    pub rotation: [f32; 2],
    pub gliding: bool,
    pub right_arm: bool,
}

pub struct RocketBlast {
    pub center: [f64; 3],
    pub area: Aabb,
    pub damage: f32,
    pub owner: Option<u128>,
    pub attached: Option<i32>,
}

impl Rocket {
    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) -> Option<ItemStack> {
        self.life = input.int_or("Life", 0);
        self.lifetime = input.int_or("LifeTime", 0);
        let stack = input.read("FireworksItem", ItemStack::decode_reported);
        let angle = input.boolean_or("ShotAtAngle", false);
        data.set(SHOT_AT_ANGLE, EntityValue::Bool(angle));
        stack
    }

    pub fn save(&self, data: &SynchedData, item: Option<&ItemStack>, put: &mut impl FnMut(&str, Tag)) {
        put("Life", Tag::Int(self.life));
        put("LifeTime", Tag::Int(self.lifetime));
        if let Some(item) = item.filter(|item| !item.is_empty()) {
            put("FireworksItem", item.encode());
        }
        put("ShotAtAngle", Tag::Byte(i8::from(data.boolean(SHOT_AT_ANGLE))));
    }
}

fn rocket_of(entity: &mut Entity) -> &mut Rocket {
    state(entity).rocket.as_mut().expect("only rockets fly as rockets")
}

pub fn hold(projectile: &mut ProjectileState, data: &mut SynchedData, stack: ItemStack) {
    data.set(ITEM, EntityValue::Item(encoded(&stack)));
    projectile.item = Some(stack);
}

pub fn ignite(entity: &mut Entity, position: [f64; 3], stack: &ItemStack) {
    entity.body.position = position;
    let Entity { behavior, data, .. } = entity;
    if let crate::game::entities::Behavior::Projectile(projectile) = behavior {
        hold(projectile, data, stack.clone());
    }
    let x = entity.random.triangle(0.0, WOBBLE);
    let z = entity.random.triangle(0.0, WOBBLE);
    entity.body.delta = [x, RISE, z];
    let tuning = rocket();
    let flights = 1 + stack.fireworks().map_or(0, |fireworks| fireworks.flight_duration);
    let [first, second] = tuning.lifetime_rolls;
    let lifetime = tuning.flight_ticks * flights + entity.random.next_int_bounded(first) + entity.random.next_int_bounded(second);
    rocket_of(entity).lifetime = lifetime;
}

pub fn new_rocket(id: i32, position: [f64; 3], stack: &ItemStack, owner: Option<(u128, i32)>) -> Option<Entity> {
    let kind = calcite_data::entity_type_id(ROCKET)?;
    let mut entity = crate::game::entities::create_entity(kind, id)?;
    ignite(&mut entity, position, stack);
    let projectile = state(&mut entity);
    projectile.owner = owner.map(|(uuid, _)| uuid);
    projectile.owner_id = owner.map(|(_, id)| id);
    Some(entity)
}

pub fn attach(entity: &mut Entity, carrier: i32) {
    entity.data.set(ATTACHED, EntityValue::Id(i32::from(OPTIONAL_UNSIGNED_INT), carrier + 1));
    rocket_of(entity).attached = Some(carrier);
}

pub fn attached(entity: &Entity) -> Option<i32> {
    super::state_of(entity).rocket.as_ref().and_then(|rocket| rocket.attached)
}

pub fn shot_at_angle(entity: &mut Entity) {
    entity.data.set(SHOT_AT_ANGLE, EntityValue::Bool(true));
}

fn explosions(entity: &Entity) -> usize {
    super::state_of(entity).item.as_ref().and_then(ItemStack::fireworks).map_or(0, |fireworks| fireworks.explosions)
}

fn blast_damage(explosions: usize) -> f32 {
    let tuning = rocket();
    if explosions == 0 { 0.0 } else { tuning.base_damage + explosions as f32 * tuning.damage_per_star }
}

fn explode(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !entity.removed {
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, EXPLODE_EVENT)));
    }
    let projectile = super::state_of(entity);
    effects.push(Effect::OwnerGameEvent(GameEvent::named(EXPLODE), entity.body.position, projectile.owner));
    let damage = blast_damage(explosions(entity));
    if damage > 0.0 {
        let attached = attached(entity);
        let blast = RocketBlast { center: entity.body.position, area: entity.bounding_box(), damage, owner: projectile.owner, attached };
        effects.push(Effect::RocketBlast(Box::new(blast)));
    }
    entity.removed = true;
}

fn accelerated(entity: &Entity) -> [f64; 3] {
    let [x, y, z] = entity.body.delta;
    if entity.data.boolean(SHOT_AT_ANGLE) {
        return [x, y, z];
    }
    let horizontal = if entity.body.collisions()[1] { STUCK_ACCELERATION } else { ACCELERATION };
    [x * horizontal, y + LIFT, z * horizontal]
}

pub fn tick<A: Airspace<Target = Member>>(
    entity: &mut Entity,
    airspace: &A,
    (owner, carrier): (Option<&Party<Member>>, Option<&Carrier>),
    (world, level): (&World, usize),
    effects: &mut Vec<Effect>,
) {
    let area = entity.bounding_box();
    let delta = entity.body.delta;
    if !state(entity).has_been_shot {
        let owner = state(entity).owner;
        effects.push(shot(entity, owner));
    }
    let projectile = state(entity);
    projectile.has_been_shot = true;
    if !projectile.left_owner {
        projectile.left_owner = flight::left_party(owner, &area, delta);
    }
    entity.base_tick(airspace.level(), effects);
    let left_owner = state(entity).left_owner;
    let owner_root = owner.map(|party| party.root);
    let can_hit = |candidate: &Candidate<Member>| left_owner || owner_root.is_none_or(|root| root != candidate.root);
    let hit = if attached(entity).is_some() {
        if let Some(carrier) = carrier {
            follow(entity, carrier, effects);
        }
        let context = collision_context(entity);
        flight::hit_on_move(airspace, (entity.body.position, entity.body.delta), &entity.bounding_box(), flight::margin(entity.tick_count), &context, can_hit)
    } else {
        let movement = accelerated(entity);
        entity.body.delta = movement;
        let position = entity.body.position;
        let context = collision_context(entity);
        let hit = flight::hit_on_move(airspace, (position, movement), &entity.bounding_box(), flight::margin(entity.tick_count), &context, can_hit);
        let physique = crate::game::entities::landing::inert_physique(entity, 0.0, MOVEMENT_OFFSET).emitting_all();
        entity.body.move_by(&Place { world, level, size: entity.size() }, &physique, movement);
        effects.extend(crate::game::entities::tick::motion_effects(entity));
        entity.apply_block_effects(world, level, position, effects);
        entity.body.delta = movement;
        hit
    };
    if !entity.no_physics && !entity.removed && !matches!(hit, HitResult::Miss(_)) {
        land(entity, &hit, (airspace, world, level), effects);
        entity.body.needs_sync = true;
    }
    entity.body.rotation = flight::turned(entity.body.rotation, entity.body.delta);
    finish_tick(entity, effects);
}

fn boosted(carrier: &Carrier) -> [f64; 3] {
    let tuning = rocket();
    let [y_rot, x_rot] = carrier.rotation;
    let look = view_vector(x_rot, y_rot);
    let movement = carrier.delta;
    [0, 1, 2].map(|axis| movement[axis] + (look[axis] * tuning.boost_push + (look[axis] * tuning.boost_speed - movement[axis]) * tuning.boost_blend))
}

fn hand_offset(carrier: &Carrier) -> [f64; 3] {
    let tuning = rocket();
    let turn = if carrier.right_arm { tuning.hand_yaw } else { -tuning.hand_yaw };
    view_vector(0.0, carrier.rotation[0] + turn).map(|axis| axis * tuning.hand_reach)
}

fn follow(entity: &mut Entity, carrier: &Carrier, effects: &mut Vec<Effect>) {
    let (delta, offset) = if carrier.gliding {
        let delta = boosted(carrier);
        effects.push(Effect::Boost(carrier.connection, delta));
        (delta, hand_offset(carrier))
    } else {
        (carrier.delta, [0.0; 3])
    };
    entity.body.position = [0, 1, 2].map(|axis| carrier.position[axis] + offset[axis]);
    entity.body.delta = delta;
}

fn land<A: Airspace<Target = Member>>(entity: &mut Entity, hit: &flight::Hit<Member>, (airspace, world, level): (&A, &World, usize), effects: &mut Vec<Effect>) {
    match hit {
        HitResult::Entity(struck) => {
            if let Some(deflection) = super::deflected(entity, &struck.entity) {
                effects.extend(deflection);
                return;
            }
            let owner = state(entity).owner;
            effects.extend(airspace.redirect(hit, owner));
            explode(entity, effects);
            effects.extend(projectile_land(entity, hit, airspace.level()));
        }
        HitResult::Block(block) if !block.world_border && airspace.level().block(block.pos).is_air() => {}
        HitResult::Block(block) => {
            entity.inside_block((world, level), block.pos, effects);
            if explosions(entity) > 0 {
                explode(entity, effects);
            }
            effects.push(super::block_impact(entity, block));
            effects.extend(projectile_land(entity, hit, airspace.level()));
        }
        HitResult::Miss(_) => {}
    }
}

fn finish_tick(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if rocket_of(entity).life == 0 && !entity.silent() {
        let position = entity.body.position;
        let sound = Footstep { sound: sound_id(LAUNCH_SOUND).into(), volume: rocket().launch_volume, pitch: 1.0, position };
        effects.push(Effect::Sound(sound, AMBIENT));
    }
    let rocket = rocket_of(entity);
    rocket.life += 1;
    if rocket.life > rocket.lifetime {
        explode(entity, effects);
    }
    if entity.removed {
        effects.push(Effect::Discard);
    }
}
