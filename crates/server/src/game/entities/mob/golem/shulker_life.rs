use calcite_data::damage_tags::IS_PROJECTILE;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{Direction, GameEvent, StepRule, entity_is, entity_types};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::hurt::{Place, hurt_server};
use super::super::living::{health, no_ai};
use super::super::monster::HOSTILE;
use super::super::tick::alive;
use super::super::voice::sound_id;
use super::super::{MobKind, mob_mut, state, state_mut};
use super::Golem;
use super::shulker::{self, Shulker, attach_face, closed, peek_value, physical_peek, progress_box, progress_delta_box, set_attach_face, snapped};
use crate::game::entities::Entities;
use crate::game::entities::pushing::{Crowd, team_name};
use calcite_java::uuid::uuid_to_string;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::entities::vibration_source;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;
use crate::physics::Aabb;
use calcite_physics::CollisionContext;
use crate::world::World;
use crate::world::game_events::Context;
use crate::world::interaction::{has_tag, hits_border, within_border};

const MOVING_PISTON: &str = "minecraft:moving_piston";
const NOT_TELEPORTED_TO: &str = "minecraft:shulker_does_not_teleport_to";
const TELEPORT_SOUND: &str = "minecraft:entity.shulker.teleport";
const TELEPORT_GAME_EVENT: &str = "minecraft:teleport";
const TELEPORT_PARTICLES: i32 = 2016;
const PACKED_RADIUS: i32 = 8;
const TELEPORT_REACH: i32 = 8;
const TELEPORT_TRIES: usize = 5;
const ABSTRACT_ARROW: &str = "AbstractArrow";
const SHULKER_BULLET: &str = "minecraft:shulker_bullet";
const HALF_HEALTH: f32 = 0.5;
const TELEPORT_ONE_IN: i32 = 4;
const SHAPE_MARGIN: f64 = 1.0e-6;
const COLLIDE_MARGIN: f64 = 1.0e-7;
const SPLIT_REACH: f64 = 8.0;
const SPLIT_LIMIT: f32 = 5.0;

pub enum ShulkerAct {
    Teleport,
    Split { from: [f64; 3], area: Aabb },
    Push { area: Aabb, push: [f64; 3] },
    Shoot { target: i32, from: [f64; 3] },
    Unride([f64; 3]),
}

pub struct Split {
    pub color: u8,
    pub at: [f64; 3],
}

pub fn shulker_of(entity: &Entity) -> Option<&Shulker> {
    match &state(entity)?.kind {
        MobKind::Golem(Golem::Shulker(shulker)) => Some(shulker),
        _ => None,
    }
}

fn shulker_mut(entity: &mut Entity) -> Option<&mut Shulker> {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return None;
    };
    match &mut mob.kind {
        MobKind::Golem(Golem::Shulker(shulker)) => Some(shulker),
        _ => None,
    }
}

static SHULKER_KIND: std::sync::LazyLock<Option<usize>> = std::sync::LazyLock::new(|| calcite_data::entity_type_id(super::SHULKER));

pub fn is_shulker(entity: &Entity) -> bool {
    Some(entity.kind) == *SHULKER_KIND
}

pub fn face_forward(entity: &mut Entity) {
    entity.body.rotation[0] = 0.0;
    entity.body.head = 0.0;
    let x_rot = entity.body.rotation[1];
    if let Some(mob) = state_mut(entity) {
        mob.living.y_rot_o = 0.0;
        mob.living.x_rot_o = x_rot;
    }
}

pub fn attach_axis(entity: &Entity) -> usize {
    attach_face(&entity.data).axis()
}

pub fn started_riding(entity: &mut Entity) {
    if is_shulker(entity) {
        set_attach_face(&mut entity.data, Direction::Down);
    }
}

pub fn collidable(entity: &Entity) -> bool {
    is_shulker(entity) && alive(entity)
}

pub fn size(entity: &Entity) -> f32 {
    state(entity).map_or(1.0, |mob| shulker::scale(mob.living.attributes.scale()))
}

pub fn bounding_box(entity: &Entity) -> Option<Aabb> {
    let shulker = shulker_of(entity)?;
    Some(shulker.bounding_box(&entity.data, size(entity), entity.body.position))
}

pub fn settle_position(entity: &mut Entity) {
    let passenger = entity.vehicle.is_some();
    settle_at(entity, passenger);
}

fn settle_at(entity: &mut Entity, passenger: bool) {
    if !is_shulker(entity) {
        return;
    }
    if !passenger {
        entity.body.position = snapped(entity.body.position);
    }
    let block = entity.body.block_position();
    let tick_count = entity.tick_count;
    let Some(shulker) = shulker_mut(entity) else {
        return;
    };
    let moved = shulker.block.is_some_and(|known| known != block);
    shulker.block = Some(block);
    if moved && tick_count != 0 {
        let (slot, value) = peek_value(0);
        entity.data.set(slot, value);
        entity.body.needs_sync = true;
    }
}

pub fn tick_start(entity: &mut Entity) {
    if !is_shulker(entity) {
        return;
    }
    entity.body.delta = [0.0; 3];
    settle_position(entity);
}

pub fn join_team(entity: &mut Entity, crowd: &Crowd) {
    let uuid = entity.uuid;
    if let Some(shulker) = shulker_mut(entity) {
        shulker.on_team = team_name(crowd.board, || uuid_to_string(uuid)).is_some();
    }
}

pub fn travel(entity: &mut Entity) -> bool {
    if !is_shulker(entity) {
        return false;
    }
    entity.body.delta = [0.0; 3];
    entity.body.on_ground = false;
    true
}

pub fn tick_end(entity: &mut Entity, store: &Entities, world: &World, level: usize, effects: &mut Vec<Effect>) {
    if !is_shulker(entity) {
        return;
    }
    entity.body.delta = [0.0; 3];
    if entity.vehicle.is_none() {
        let block = entity.body.block_position();
        let footing = Footing::of(entity, (world, level), store);
        if !footing.can_stay_at(block, attach_face(&entity.data)) {
            match footing.attachable_surface(block) {
                Some(face) => set_attach_face(&mut entity.data, face),
                None => {
                    teleport_somewhere(entity, (world, level), store, effects);
                }
            }
        }
    }
    if update_peek(entity) {
        peek_changed(entity, effects);
    }
    if attach_face(&entity.data) == Direction::Down {
        let [x, y, z] = entity.body.block_position();
        let below = [x, y - 1, z];
        if world.block_state(level, below).block().step_rule() == StepRule::BrittleIce
            && crate::game::inside::living_cracks_brittle_ice(entity.kind, None, world.rules.boolean(MOB_GRIEFING))
        {
            effects.push(Effect::CrackIce(below));
        }
    }
}

fn update_peek(entity: &mut Entity) -> bool {
    let Entity { data, behavior, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        return false;
    };
    match &mut mob.kind {
        MobKind::Golem(Golem::Shulker(shulker)) => shulker.update_peek(data),
        _ => false,
    }
}

fn peek_changed(entity: &mut Entity, effects: &mut Vec<Effect>) {
    settle_position(entity);
    let Some(shulker) = shulker_of(entity) else {
        return;
    };
    let (new, old) = (physical_peek(shulker.current_peek), physical_peek(shulker.current_peek_o));
    let direction = attach_face(&entity.data).opposite();
    let size = size(entity);
    let push = (new - old) * size;
    if push <= 0.0 {
        return;
    }
    let area = progress_delta_box(size, direction, (old, new), entity.body.position);
    let push = direction.offset().map(|step| f64::from(push * step as f32));
    effects.push(Effect::Shulker(Box::new(ShulkerAct::Push { area, push })));
}

pub struct Footing<'a> {
    pub world: &'a World,
    pub level: usize,
    pub store: &'a Entities,
    pub id: i32,
    pub root: i32,
    pub position: [f64; 3],
    pub context: CollisionContext,
    pub size: f32,
}

impl<'a> Footing<'a> {
    pub fn of(entity: &Entity, (world, level): (&'a World, usize), store: &'a Entities) -> Footing<'a> {
        Footing {
            world,
            level,
            store,
            id: entity.id,
            root: entity.vehicle.map_or(entity.id, |vehicle| store.root_vehicle(vehicle)),
            position: entity.body.position,
            context: entity.collision_context(),
            size: size(entity),
        }
    }

    fn no_collision(&self, area: Aabb) -> bool {
        if !crate::physics::no_collision_for(self.world, self.level, area, &self.context) {
            return false;
        }
        let reach = area.inflate([COLLIDE_MARGIN; 3]);
        let store = self.store;
        let blocked = store.search(&reach).into_iter().filter(|&id| id != self.id).filter_map(|id| store.get(id)).any(|other| {
            crate::game::entity_collisions::can_be_collided_with(other, store.get(self.id)) && store.root_vehicle(other.id) != self.root
        });
        !blocked && !hits_border(&self.world.levels[self.level].border, self.position, &area)
    }

    pub fn can_stay_at(&self, target: [i32; 3], face: Direction) -> bool {
        let level = &self.world.levels[self.level];
        let state = level.block(target);
        let own_piston = state.block().name() == MOVING_PISTON && target == block_pos(self.position);
        if !state.is_air() && !own_piston {
            return false;
        }
        if !level.loaded_and_entity_can_stand_on_face(face.relative(target), &self.context, face.opposite()) {
            return false;
        }
        let bottom = [f64::from(target[0]) + 0.5, f64::from(target[1]), f64::from(target[2]) + 0.5];
        self.no_collision(progress_box(self.size, face.opposite(), 1.0, bottom).deflate(SHAPE_MARGIN))
    }

    fn attachable_surface(&self, target: [i32; 3]) -> Option<Direction> {
        Direction::ALL.into_iter().find(|&face| self.can_stay_at(target, face))
    }

    fn destination(&self, random: &mut LegacyRandom) -> Option<([i32; 3], Direction)> {
        let level = &self.world.levels[self.level];
        let old = block_pos(self.position);
        for _ in 0..TELEPORT_TRIES {
            let offset = [random_offset(random), random_offset(random), random_offset(random)];
            let target = [0, 1, 2].map(|axis| old[axis] + offset[axis]);
            let free = target[1] > level.min_y() && level.block(target).is_air() && within_border(&level.border, target);
            let cell = Aabb::new(target.map(f64::from), target.map(|axis| f64::from(axis + 1))).deflate(SHAPE_MARGIN);
            if !free || !self.no_collision(cell) {
                continue;
            }
            let Some(face) = self.attachable_surface(target) else {
                continue;
            };
            if !has_tag(level.block(face.relative(target)), NOT_TELEPORTED_TO) {
                return Some((target, face));
            }
        }
        None
    }
}

fn block_pos(position: [f64; 3]) -> [i32; 3] {
    position.map(|axis| axis.floor() as i32)
}

fn pack_difference(from: [i32; 3], to: [i32; 3]) -> i32 {
    let [x, y, z] = [0, 1, 2].map(|axis| (to[axis] - from[axis] + PACKED_RADIUS) & 0xFF);
    x << 16 | y << 8 | z
}

fn random_offset(random: &mut LegacyRandom) -> i32 {
    random.next_int_bounded(2 * TELEPORT_REACH + 1) - TELEPORT_REACH
}

pub fn teleport_somewhere(entity: &mut Entity, place: (&World, usize), store: &Entities, effects: &mut Vec<Effect>) -> bool {
    if no_ai(&entity.data) || !alive(entity) {
        return false;
    }
    let footing = Footing::of(entity, place, store);
    let Some((target, face)) = footing.destination(&mut entity.random) else {
        return false;
    };
    let old = entity.body.block_position();
    if entity.vehicle.is_some() || !entity.passengers.is_empty() {
        effects.push(Effect::Shulker(Box::new(ShulkerAct::Unride(entity.body.position))));
    }
    set_attach_face(&mut entity.data, face);
    if !entity.data.boolean(SILENT) {
        let step = Footstep { sound: sound_id(TELEPORT_SOUND).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
        effects.push(Effect::Sound(step, HOSTILE));
    }
    entity.body.position = [f64::from(target[0]) + 0.5, f64::from(target[1]), f64::from(target[2]) + 0.5];
    settle_at(entity, false);
    let center = old.map(|axis| f64::from(axis) + 0.5);
    effects.push(Effect::GameEvent(GameEvent::named(TELEPORT_GAME_EVENT), center, Context::of(Some(vibration_source(entity)), None)));
    effects.push(Effect::LevelEvent(TELEPORT_PARTICLES, old, pack_difference(old, entity.body.block_position())));
    let (slot, value) = peek_value(0);
    entity.data.set(slot, value);
    mob_mut(&mut entity.behavior).target = None;
    true
}

fn arrow(source: &DamageSource) -> bool {
    source.direct.as_ref().is_some_and(|direct| entity_is(direct.kind, ABSTRACT_ARROW))
}

fn bullet(source: &DamageSource) -> bool {
    source.direct.as_ref().is_some_and(|direct| entity_types()[direct.kind].name == SHULKER_BULLET)
}

pub fn hurt(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    if closed(&entity.data) && arrow(source) {
        return false;
    }
    let from = entity.body.position;
    let area = entity.bounding_box();
    if !hurt_server(entity, source, amount, place, effects) {
        return false;
    }
    let max_health = state(entity).map_or(0.0, |mob| mob.living.max_health());
    if health(&entity.data) < max_health * HALF_HEALTH && entity.random.next_int_bounded(TELEPORT_ONE_IN) == 0 {
        effects.push(Effect::Shulker(Box::new(ShulkerAct::Teleport)));
    } else if source.is(IS_PROJECTILE) && bullet(source) {
        effects.push(Effect::Shulker(Box::new(ShulkerAct::Split { from, area })));
    }
    true
}

pub fn split(
    entity: &mut Entity,
    place: (&World, usize),
    store: &Entities,
    (from, area): ([f64; 3], Aabb),
    level_random: &mut LegacyRandom,
    effects: &mut Vec<Effect>,
) -> Option<Split> {
    if closed(&entity.data) || !teleport_somewhere(entity, place, store, effects) {
        return None;
    }
    let reach = area.inflate([SPLIT_REACH; 3]);
    let mut count = store.search(&reach).into_iter().filter_map(|id| store.get(id)).filter(|other| is_shulker(other) && alive(other)).count();
    if alive(entity) && entity.bounding_box().intersects(&reach) && store.get(entity.id).is_none() {
        count += 1;
    }
    let failure = (count as f32 - 1.0) / SPLIT_LIMIT;
    (level_random.next_float() >= failure).then(|| Split { color: shulker::dye(&entity.data).map_or(shulker::NO_COLOR, |dye| dye as u8), at: from })
}
