use calcite_data::FluidType;
use calcite_items::{ItemStack, Patch};
use calcite_protocol::play::EntityValue;

use super::Entities;
use super::data::SynchedData;
use super::load_codecs::uuid;
use crate::game::value_input::Input;
use super::entity::{Behavior, Entity};
use super::tick::Effect;
use super::sections::block_of;
use crate::game::Game;
use crate::game::component::{self, Component, Decoding};
use crate::game::play::body::Place;
use crate::physics::{horizontal_squared, length_squared, no_collision_at};
use crate::world::{Level, World};

pub const ITEM: u8 = 8;
const MERGE_REACH: [f64; 3] = [0.5, 0.0, 0.5];
const GRAVITY: f64 = 0.04;
const FLOATING_DEPTH: f64 = 0.1_f32 as f64;
const WATER_DRAG: f64 = 0.99_f32 as f64;
const LAVA_DRAG: f64 = 0.95_f32 as f64;
const SINKING: f64 = 0.06_f32 as f64;
const FLOAT_LIFT: f64 = 5.0e-4_f32 as f64;
const AIR_DRAG: f32 = 0.98;
const MOVEMENT_OFFSET: f32 = 0.999_999;
const OVERLAP_MARGIN: f64 = 1.0e-7;
const RESTING_SPEED: f32 = 1.0e-5;
const RESTING_PERIOD: i32 = 4;
const BOUNCE: f64 = -0.5;
const MOVED_MERGE_RATE: i32 = 2;
const RESTING_MERGE_RATE: i32 = 40;
const SYNC_CHANGE: f64 = 0.01;
pub const LIFETIME: i32 = 6000;
pub const NEVER_PICK_UP: i32 = 32767;
pub const UNLIMITED_LIFETIME: i32 = -32768;
const DEFAULT_HEALTH: i32 = 5;
const MERGE_STACK_LIMIT: i32 = 64;

#[repr(C)]
pub struct ItemState {
    pub age: i32,
    pub pickup_delay: i32,
    pub health: i32,
    pub stack: ItemStack,
    pub spilled: Vec<ItemStack>,
    pub thrower: Option<u128>,
    pub target: Option<u128>,
}

impl ItemState {
    pub fn new() -> (ItemState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::Item(encoded(&empty())));
        let state = ItemState {
            stack: empty(),
            age: 0,
            pickup_delay: 0,
            health: DEFAULT_HEALTH,
            thrower: None,
            target: None,
            spilled: Vec::new(),
        };
        (state, data)
    }

    pub fn set_stack(&mut self, data: &mut SynchedData, stack: ItemStack) {
        data.set(ITEM, EntityValue::Item(encoded(&stack)));
        self.stack = stack;
    }

    pub fn shrunk_in_place(&self, data: &mut SynchedData) {
        data.set_unsent(ITEM, EntityValue::Item(encoded(&self.stack)));
    }

    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) -> bool {
        self.health = i32::from(input.short_or("Health", DEFAULT_HEALTH as i16));
        self.age = i32::from(input.short_or("Age", 0));
        self.pickup_delay = i32::from(input.short_or("PickupDelay", 0));
        self.target = input.read("Owner", uuid);
        self.thrower = input.read("Thrower", uuid);
        let stack = input.read("Item", ItemStack::decode_reported).unwrap_or_else(empty);
        let present = !stack.is_empty();
        self.set_stack(data, stack);
        present
    }

    pub fn name(&self) -> Component {
        component::decode(&Decoding::new(), &crate::game::item_display::item_name(&self.stack))
            .into_result()
            .unwrap_or_else(|_| Component::literal(String::new()))
    }

    pub fn is_mergable(&self, alive: bool) -> bool {
        alive
            && self.pickup_delay != NEVER_PICK_UP
            && self.age != UNLIMITED_LIFETIME
            && self.age < LIFETIME
            && self.stack.count < self.stack.max_stack_size()
    }

    pub fn can_merge_with(&self, other: &ItemState) -> bool {
        self.target == other.target && self.stack.mergable_with(&other.stack)
    }

    pub fn absorb(&mut self, data: &mut SynchedData, (from, from_data): (&mut ItemState, &mut SynchedData)) {
        let merged = self.stack.merged_from(&mut from.stack, MERGE_STACK_LIMIT);
        from.shrunk_in_place(from_data);
        self.set_stack(data, merged);
        self.pickup_delay = self.pickup_delay.max(from.pickup_delay);
        self.age = self.age.min(from.age);
    }
}

pub fn encoded(stack: &ItemStack) -> Vec<u8> {
    let mut bytes = Vec::new();
    ItemStack::write_optional((!stack.is_empty()).then_some(stack), &mut bytes);
    bytes
}

fn empty() -> ItemStack {
    ItemStack::new(0, 0, Patch::default())
}

fn state(entity: &mut Entity) -> &mut ItemState {
    match &mut entity.behavior {
        Behavior::Item(item) => item,
        _ => unreachable!("only items tick as items"),
    }
}

pub struct Rest {
    merge_due: bool,
    old_delta: [f64; 3],
}

pub fn tick_motion(entity: &mut Entity, world: &World, level: usize, effects: &mut Vec<Effect>) -> Rest {
    let item = state(entity);
    if item.pickup_delay > 0 && item.pickup_delay != NEVER_PICK_UP {
        item.pickup_delay -= 1;
    }
    let old_block = block_of(entity.body.position);
    let old_position = entity.body.position;
    let old_delta = entity.body.delta;
    let gravity = entity.gravity(GRAVITY);
    if entity.in_water() && entity.fluid_height(FluidType::is_water) > FLOATING_DEPTH {
        float(entity, WATER_DRAG);
    } else if entity.in_lava() && entity.fluid_height(FluidType::is_lava) > FLOATING_DEPTH {
        float(entity, LAVA_DRAG);
    } else {
        entity.apply_gravity(gravity);
    }
    let size = entity.size();
    let area = entity.body.area(size).deflate(OVERLAP_MARGIN);
    entity.no_physics = !no_collision_at(world, level, (area, entity.body.position), &entity.collision_context(), &entity.body.colliders);
    if entity.no_physics {
        let area = entity.body.area(size);
        let [x, _, z] = entity.body.position;
        super::motion::move_towards_closest_space(entity, world, level, [x, (area.min[1] + area.max[1]) / 2.0, z]);
    }
    let resting = entity.body.on_ground
        && horizontal_squared(entity.body.delta) <= f64::from(RESTING_SPEED)
        && (entity.tick_count + entity.id) % RESTING_PERIOD != 0;
    if resting {
        entity.apply_block_effects_for_last_movements(world, level, old_position, effects);
    } else {
        let place = Place { world, level, size };
        let physique = physique(entity);
        let delta = entity.body.delta;
        entity.body.move_by(&place, &physique, delta);
        entity.apply_block_effects(world, level, old_position, effects);
        let mut ground_friction = AIR_DRAG;
        if entity.body.on_ground {
            let below = entity.body.on_pos_below(&place, MOVEMENT_OFFSET);
            ground_friction *= world.block_state(level, below).friction();
        }
        let [x, y, z] = entity.body.delta;
        entity.body.delta = [
            x * f64::from(ground_friction),
            y * f64::from(AIR_DRAG),
            z * f64::from(ground_friction),
        ];
        if entity.body.on_ground && entity.body.delta[1] < 0.0 {
            entity.body.delta[1] *= BOUNCE;
        }
    }
    let moved = block_of(entity.body.position) != old_block;
    let rate = if moved { MOVED_MERGE_RATE } else { RESTING_MERGE_RATE };
    Rest { merge_due: entity.tick_count % rate == 0, old_delta }
}

pub fn finish_rest(entity: &mut Entity, rest: &Rest, store: &mut Entities, place: &Level, discarded: &mut Vec<i32>) -> Vec<Effect> {
    if rest.merge_due {
        merge_with_neighbours(entity, store, discarded);
    }
    let mut effects = Vec::new();
    finish_tick(entity, rest.old_delta, place, &mut effects);
    effects
}

fn float(entity: &mut Entity, drag: f64) {
    let [x, y, z] = entity.body.delta;
    let lift = if y < SINKING { FLOAT_LIFT } else { 0.0 };
    entity.body.delta = [x * drag, y + lift, z * drag];
}

fn finish_tick(entity: &mut Entity, old_delta: [f64; 3], place: &Level, effects: &mut Vec<Effect>) {
    let item = state(entity);
    if item.age != UNLIMITED_LIFETIME {
        item.age += 1;
    }
    let expired = item.age >= LIFETIME;
    entity.update_fluid_interaction(place, effects);
    if entity.in_any_fluid() {
        entity.body.needs_sync = true;
    }
    let change = [0, 1, 2].map(|axis| entity.body.delta[axis] - old_delta[axis]);
    if length_squared(change) > SYNC_CHANGE {
        entity.body.needs_sync = true;
    }
    if expired {
        entity.removed = true;
    }
}

pub fn merge_with_neighbours(entity: &mut Entity, store: &mut Entities, discarded: &mut Vec<i32>) {
    if !mergable(entity) {
        return;
    }
    let area = entity.bounding_box().inflate(MERGE_REACH);
    let neighbours: Vec<i32> = store
        .search(&area)
        .into_iter()
        .filter(|id| store.get(*id).is_some_and(mergable))
        .collect();
    for id in neighbours {
        let Some(other) = store.get_mut(id) else {
            continue;
        };
        if !mergable(other) {
            continue;
        }
        try_to_merge(entity, other);
        if other.removed {
            discarded.push(id);
        }
        if entity.removed {
            break;
        }
    }
}

fn mergable(entity: &Entity) -> bool {
    match &entity.behavior {
        Behavior::Item(item) => item.is_mergable(!entity.removed),
        _ => false,
    }
}

fn try_to_merge(this: &mut Entity, other: &mut Entity) {
    let (Behavior::Item(this_item), Behavior::Item(other_item)) = (&mut this.behavior, &mut other.behavior) else {
        return;
    };
    if !this_item.can_merge_with(other_item) {
        return;
    }
    if other_item.stack.count < this_item.stack.count {
        this_item.absorb(&mut this.data, (other_item, &mut other.data));
        other.removed = other_item.stack.is_empty();
    } else {
        other_item.absorb(&mut other.data, (this_item, &mut this.data));
        this.removed = this_item.stack.is_empty();
    }
}

pub fn physique(entity: &Entity) -> crate::game::play::body::Physique {
    super::landing::inert_physique(entity, GRAVITY, MOVEMENT_OFFSET)
}

fn ticks_in_place(entity: &Entity) -> bool {
    let filled = matches!(&entity.behavior, Behavior::Item(item) if !item.stack.is_empty());
    filled && !entity.removed && entity.vehicle.is_none() && entity.passengers.is_empty() && entity.leash.is_none() && entity.portal.is_none()
}

impl Game {
    pub(super) fn tick_item_in_place(&mut self, level: usize, id: i32) -> bool {
        let Game { entities, shared, .. } = self;
        let store = &mut entities[level];
        let collidables = store.collidables();
        let Some(entity) = store.unmoved_mut(id) else {
            return false;
        };
        if collidables || !ticks_in_place(entity) {
            return false;
        }
        entity.body.colliders.clear();
        entity.wetness.controller_motion = None;
        entity.wetness.vehicle_cover = None;
        let before = entity.body.position;
        super::tick::begin_tick(entity);
        if entity.portal_cooldown > 0 {
            entity.portal_cooldown -= 1;
        }
        let mut effects = Vec::new();
        let rest = super::tick::tick_item(entity, &shared.world, level, &mut effects);
        effects.extend(super::tick::motion_effects(entity));
        let settled = effects.is_empty() && !entity.removed && !rest.merge_due && entity.body.position == before;
        if settled {
            finish_tick(entity, rest.old_delta, &shared.world.levels[level], &mut effects);
        }
        let (removed, position) = (entity.removed, entity.body.position);
        store.resettle(id);
        self.apply_tracking_changes(level);
        if position != before {
            self.update_entity_waypoint(level, id);
        }
        let discarded = self.apply_entity_effects(level, id, position, effects);
        if removed && !discarded {
            self.discard_entity(level, id);
        }
        if !removed && !settled {
            self.finish_item_in_place(level, id, &rest);
        }
        true
    }

    fn finish_item_in_place(&mut self, level: usize, id: i32, rest: &Rest) {
        let merges = rest.merge_due && self.entities[level].get(id).is_some_and(mergable);
        if merges {
            self.finish_item_tick(level, id, rest);
            return;
        }
        let Game { entities, shared, .. } = self;
        let store = &mut entities[level];
        let Some(entity) = store.unmoved_mut(id).filter(|entity| !entity.removed) else {
            return;
        };
        let mut effects = Vec::new();
        finish_tick(entity, rest.old_delta, &shared.world.levels[level], &mut effects);
        let (removed, position) = (entity.removed, entity.body.position);
        store.resettle(id);
        self.apply_tracking_changes(level);
        let discarded = self.apply_entity_effects(level, id, position, effects);
        if removed && !discarded {
            self.discard_entity(level, id);
        }
    }

    pub(in crate::game) fn merge_teleported_item(&mut self, level: usize, id: i32) {
        if !self.entities[level].get(id).is_some_and(mergable) {
            return;
        }
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let mut discarded = Vec::new();
        merge_with_neighbours(&mut entity, &mut self.entities[level], &mut discarded);
        let removed = entity.removed;
        self.entities[level].restore(entity);
        self.apply_tracking_changes(level);
        for other in discarded {
            self.discard_entity(level, other);
        }
        if removed {
            self.discard_entity(level, id);
        }
    }

    pub(super) fn finish_item_tick(&mut self, level: usize, id: i32, rest: &Rest) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        if entity.removed {
            self.entities[level].restore(entity);
            return;
        }
        let mut discarded = Vec::new();
        let effects = finish_rest(&mut entity, rest, &mut self.entities[level], &self.shared.world.levels[level], &mut discarded);
        let (removed, position) = (entity.removed, entity.body.position);
        self.entities[level].restore(entity);
        self.apply_tracking_changes(level);
        for other in discarded {
            self.discard_entity(level, other);
        }
        let discarded = self.apply_entity_effects(level, id, position, effects);
        if removed && !discarded {
            self.discard_entity(level, id);
        }
    }
}
