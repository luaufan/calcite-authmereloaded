use calcite_items::EquipmentSlot;
use calcite_java::mth::floor;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::living::health;
use super::mob_mut;
use super::wear::hurt_and_break;
use crate::game::entities::data::TICKS_FROZEN;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::world::{LightReader, World};
use calcite_lighting::LightLayer;

pub const EXPERIENCE: i32 = 5;
pub const HOSTILE: i32 = crate::game::sounds::HOSTILE;
const BRIGHT: f32 = 0.5;
const IDLE_IN_LIGHT: i32 = 2;
const BURN_ROLL: f32 = 30.0;
const BURN_THRESHOLD: f32 = 0.4;
const BURN_SCALE: f32 = 2.0;
const SUN_BURN_TICKS: i32 = 160;
const OPEN_SKY: i32 = 15;
const HELMET_WEAR: i32 = 2;

pub fn walk_target_value(level: &dyn crate::game::spawning::SpawnView, block: [i32; 3]) -> f32 {
    -level.pathfinding_cost_from_light(block)
}

fn eye_block_at([x, y, z]: [f64; 3], eye_height: f32) -> [i32; 3] {
    [floor(x), floor(y + f64::from(eye_height)), floor(z)]
}

fn eye_block(entity: &Entity) -> [i32; 3] {
    eye_block_at(entity.body.position, entity.size().eye_height)
}

pub fn magic_value_at(world: &World, level: usize, position: [f64; 3], eye_height: f32) -> f32 {
    let [x, _, z] = position;
    let column = [floor(x), world.levels[level].dimension_type.min_y, floor(z)];
    if world.is_loaded(level, column) { world.levels[level].light_magic_value(eye_block_at(position, eye_height)) } else { 0.0 }
}

pub fn entity_magic_value(entity: &Entity, world: &World, level: usize) -> f32 {
    magic_value_at(world, level, entity.body.position, entity.size().eye_height)
}

fn always_bright(kind: &super::MobKind) -> bool {
    match kind {
        super::MobKind::Raider(_) => true,
        super::MobKind::Nether(nether) => nether.always_bright(),
        super::MobKind::Hostile(hostile) => hostile.always_bright(),
        _ => false,
    }
}

pub fn update_no_action_time(entity: &mut Entity, world: &World, level: usize) {
    if always_bright(&mob_mut(&mut entity.behavior).kind) || entity_magic_value(entity, world, level) > BRIGHT {
        mob_mut(&mut entity.behavior).living.no_action_time += IDLE_IN_LIGHT;
    }
}

fn sun_burn_tick(entity: &mut Entity, world: &World, level: usize) -> bool {
    if !world.levels[level].attribute_flag(calcite_data::env_ids::MONSTERS_BURN, entity.body.position) {
        return false;
    }
    let brightness = entity_magic_value(entity, world, level);
    if brightness <= BRIGHT || entity.random.next_float() * BURN_ROLL >= (brightness - BURN_THRESHOLD) * BURN_SCALE {
        return false;
    }
    let sheltered = entity.wetness.in_water() || entity.in_rain(&world.levels[level]) || entity.in_powder_snow || entity.was_in_powder_snow;
    !sheltered && world.levels[level].brightness(LightLayer::Sky, eye_block(entity)) >= OPEN_SKY
}

pub fn ignite(entity: &mut Entity, ticks: i32) {
    let ticks = match super::state(entity) {
        Some(mob) => {
            let burning_time = mob.living.attributes.value(calcite_data::attribute_ids::BURNING_TIME);
            calcite_java::mth::ceil_double(f64::from(ticks) * burning_time)
        }
        None => ticks,
    };
    if entity.fire_ticks < ticks {
        entity.fire_ticks = ticks;
    }
    entity.data.set(TICKS_FROZEN, EntityValue::Int(0));
}

fn sun_protection_slot(entity: &Entity) -> EquipmentSlot {
    match super::equine::equine(entity) {
        Some(equine) if equine.breed == super::equine::Breed::Zombie => EquipmentSlot::Body,
        _ if super::nautilus::nautilus(entity).is_some_and(|nautilus| nautilus.zombie) => EquipmentSlot::Body,
        _ => EquipmentSlot::Head,
    }
}

pub fn burn_in_daylight(entity: &mut Entity, (world, level): (&World, usize), level_random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    if !calcite_data::burns_in_daylight(entity.kind) || entity.removed || health(&entity.data) <= 0.0 {
        return;
    }
    if !sun_burn_tick(entity, world, level) {
        return;
    }
    let slot = sun_protection_slot(entity);
    match mob_mut(&mut entity.behavior).equipment.get(slot) {
        Some(helmet) if helmet.is_damageable() => {
            let wear = entity.random.next_int_bounded(HELMET_WEAR);
            hurt_and_break(entity, (slot, wear), (&world.levels[level], level_random), effects);
        }
        Some(_) => {}
        None => ignite(entity, SUN_BURN_TICKS),
    }
}
