use calcite_data::{Direction, GameEvent, entity_types};
use calcite_items::{ItemStack, Value};
use calcite_java::mth::wrap_degrees;
use calcite_random::RandomSource;

use super::Game;
use super::entities::mob::{self, SpawnReason};
use super::entities::{Behavior, Entity, StoreHost, create_entity};
use super::shared::Shared;
use super::entity_placing::spawn_offset;
use crate::world::World;
use crate::world::dispensing::{Outcome, Source as DispenseSource};
use crate::world::game_events::{Context, Source};

const ENTITY_DATA: &str = "minecraft:entity_data";
const ENTITY_PLACE: &str = "minecraft:entity_place";
const PEACEFUL: u8 = 0;
const FULL_TURN: f32 = 360.0;
const BLOCK_CENTER: f64 = 0.5;

pub struct Hatching {
    pub entity: Entity,
    pub spawn_pos: [i32; 3],
    pub source: Source,
    pub egg: Option<ItemStack>,
}

pub fn egg_type(stack: &ItemStack) -> Option<usize> {
    match stack.component(ENTITY_DATA)?.field(0) {
        Value::Reference(kind) => Some(*kind as usize),
        _ => None,
    }
}

pub fn can_spawn(kind: usize, difficulty: u8) -> bool {
    entity_types()[kind].peaceful || difficulty != PEACEFUL
}

pub fn create_placed(stack: &ItemStack, kind: usize, placement: ([i32; 3], bool, bool), (world, level, id): (&mut World, usize, i32), reason: SpawnReason) -> Option<Entity> {
    let mut entity = create_at(kind, placement, (world, level, id), reason)?;
    entity.apply_stack_config(stack);
    Some(entity)
}

pub fn create_at(kind: usize, placement: ([i32; 3], bool, bool), (world, level, id): (&mut World, usize, i32), reason: SpawnReason) -> Option<Entity> {
    let mut entity = snapped(kind, placement, (world, level, id))?;
    if matches!(entity.behavior, Behavior::Mob(_)) {
        mob::finalize_spawn(&mut entity, world, level, reason, &mut mob::NoHost);
    }
    Some(entity)
}

pub fn snapped(kind: usize, (spawn_pos, try_move_down, moved_up): ([i32; 3], bool, bool), (world, level, id): (&mut World, usize, i32)) -> Option<Entity> {
    let mut entity = create_entity(kind, id)?;
    let [x, y, z] = [f64::from(spawn_pos[0]) + BLOCK_CENTER, f64::from(spawn_pos[1]), f64::from(spawn_pos[2]) + BLOCK_CENTER];
    let y_offset = if try_move_down {
        entity.body.position = [x, y + 1.0, z];
        spawn_offset(world, level, spawn_pos, &entity.bounding_box(), moved_up)
    } else {
        0.0
    };
    let yaw = wrap_degrees(world.levels[level].random.next_float() * FULL_TURN);
    entity.body.rotation = [yaw, 0.0];
    entity.snap_to([x, y + y_offset, z]);
    entity.body.head = yaw;
    if let Behavior::Mob(state) = &mut entity.behavior {
        state.living.y_body_rot = yaw;
    }
    Some(entity)
}

impl Game {
    pub(in crate::game) fn dispense_spawn_egg(&mut self, level: usize, source: DispenseSource, stack: &mut ItemStack) -> Outcome {
        let Some(kind) = egg_type(stack) else {
            return Outcome::Failure;
        };
        if !can_spawn(kind, self.shared.difficulty()) {
            return Outcome::Failure;
        }
        let id = self.shared.next_entity_id();
        let target = source.target();
        let Some(entity) = snapped(kind, (target, source.facing != Direction::Up, false), (&mut self.shared.world, level, id)) else {
            return Outcome::Failure;
        };
        let hatched = self.finalize_egg(level, entity, stack, SpawnReason::Dispenser);
        let at = source.pos.map(|axis| f64::from(axis) + BLOCK_CENTER);
        stack.count -= 1;
        self.place_hatched_at(level, hatched, (at, Context::of(None, None)));
        Outcome::Success
    }

    fn finalize_egg(&mut self, level: usize, mut entity: Entity, stack: &ItemStack, reason: SpawnReason) -> (Entity, Option<Entity>) {
        let rider = self.finalize_hosted(level, &mut entity, reason);
        self.play_copper_spawn_sound(level, &entity);
        entity.apply_stack_config(stack);
        (entity, rider)
    }

    pub(in crate::game) fn finalize_hosted(&mut self, level: usize, entity: &mut Entity, reason: SpawnReason) -> Option<Entity> {
        if !matches!(entity.behavior, Behavior::Mob(_)) {
            return None;
        }
        let Shared { world, entity_ids, .. } = &mut self.shared;
        let mut host = StoreHost { store: &self.entities[level], ids: entity_ids, jockey: None };
        mob::finalize_spawn(entity, world, level, reason, &mut host);
        let jockey = host.jockey;
        self.seat_jockey(level, entity, jockey)
    }

    pub(in crate::game) fn place_hatched(&mut self, level: usize, hatching: Hatching) {
        let Hatching { entity, spawn_pos, source, egg } = hatching;
        let hatched = match egg {
            Some(stack) => self.finalize_egg(level, entity, &stack, SpawnReason::SpawnItemUse),
            None => (entity, None),
        };
        let at = spawn_pos.map(|axis| f64::from(axis) + BLOCK_CENTER);
        self.place_hatched_at(level, hatched, (at, Context::of(Some(source), None)));
    }

    pub(in crate::game) fn place_hatched_at(&mut self, level: usize, (entity, rider): (Entity, Option<Entity>), (at, context): ([f64; 3], Context)) {
        self.spawn_sounding(level, entity, rider);
        self.shared.world.levels[level].game_event(GameEvent::named(ENTITY_PLACE), at, context);
    }

    pub(in crate::game) fn spawn_sounding(&mut self, level: usize, mut entity: Entity, rider: Option<Entity>) {
        let (id, position) = (entity.id, entity.body.position);
        let glimpses = self.player_glimpses(level);
        let world = &mut self.shared.world;
        let mut level_random = std::mem::replace(&mut *world.levels[level].random, calcite_random::LegacyRandom::new(0));
        let sounds: Vec<_> = mob::play_ambient_sound(&mut entity, (&*world, level), (&mut level_random, &glimpses)).into_iter().collect();
        *world.levels[level].random = level_random;
        self.add_with_uuid(level, entity);
        if let Some(rider) = rider {
            self.add_with_uuid(level, rider);
        }
        self.apply_entity_effects(level, id, position, sounds);
    }
}
