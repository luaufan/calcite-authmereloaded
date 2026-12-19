use calcite_ai::{FOX_DEFENDING, FOX_FACEPLANTED, FOX_INTERESTED, FOX_CROUCHING, FOX_SITTING, FOX_SLEEPING};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::super::hurt::Place;
use super::super::living::no_ai;
use super::super::spawn::{Circumstances, SpawnGroup, finalize_mob};
use super::super::wearing::set_item_slot;
use super::super::{MobKind, mob_mut, state};
use super::fox::{self, Fox};
use super::Fauna;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::{NEUTRAL, sound_id};
use crate::world::Level;
use crate::world::destroy_event::destroyed_by;

const EAT_AFTER: i32 = 600;
const NIBBLE_AFTER: i32 = 560;
const NIBBLE_CHANCE: f32 = 0.1;
const NIBBLE_EVENT: u8 = 45;
const AGGRO_CHANCE: f32 = 0.05;
const FACEPLANT_DUST_CHANCE: f32 = 0.2;
const BABY_AGE: i32 = -24000;
const BABY_GROUP: i32 = 2;
const MOUTH_CHANCE: f32 = 0.2;
const MOUTH_ODDS: [f32; 5] = [0.05, 0.2, 0.4, 0.6, 0.8];
const MOUTH_ITEMS: [&str; 6] = ["minecraft:emerald", "minecraft:egg", "", "minecraft:wheat", "minecraft:leather", "minecraft:feather"];
const RABBIT_INDEX: usize = 2;
const RABBIT_FOOT: &str = "minecraft:rabbit_foot";
const RABBIT_HIDE: &str = "minecraft:rabbit_hide";
const SPIT_HEIGHT: f64 = 1.0;

pub fn is_fox(entity: &Entity) -> bool {
    matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Fauna(Fauna::Fox(_))))
}

pub fn is_asleep(entity: &Entity) -> bool {
    fox::has(&entity.data, FOX_SLEEPING)
}

pub fn is_crouching(entity: &Entity) -> bool {
    fox::has(&entity.data, FOX_CROUCHING)
}

fn fox_mut(entity: &mut Entity) -> Option<&mut Fox> {
    match &mut mob_mut(&mut entity.behavior).kind {
        MobKind::Fauna(Fauna::Fox(fox)) => Some(fox),
        _ => None,
    }
}

fn mouth(entity: &Entity) -> Option<&ItemStack> {
    state(entity)?.equipment.get(EquipmentSlot::MainHand).filter(|stack| !stack.is_empty())
}

fn sound(entity: &Entity, sound: u32, volume: f32, pitch: f32) -> Option<Effect> {
    let step = Footstep { sound: sound.into(), volume, pitch, position: entity.body.position };
    (!entity.data.boolean(SILENT)).then_some(Effect::Sound(step, NEUTRAL))
}

pub fn eating_sound(entity: &Entity) -> Option<Effect> {
    if !is_fox(entity) {
        return None;
    }
    sound(entity, sound_id("minecraft:entity.fox.eat"), 1.0, 1.0)
}

fn consumable_food(stack: &ItemStack) -> bool {
    stack.food().is_some() && stack.consumable().is_some()
}

pub fn ai_step_start(entity: &mut Entity, targeting: bool, alive: bool, place: &Place, effects: &mut Vec<Effect>) {
    if !is_fox(entity) {
        return;
    }
    if alive && !no_ai(&entity.data) {
        let ticks = fox_mut(entity).map_or(0, |fox| {
            fox.ticks_since_eaten += 1;
            fox.ticks_since_eaten
        });
        let edible = mouth(entity).is_some_and(consumable_food);
        if edible && !targeting && entity.body.on_ground && !fox::has(&entity.data, FOX_SLEEPING) {
            if ticks > EAT_AFTER {
                eat(entity, place, effects);
                if let Some(fox) = fox_mut(entity) {
                    fox.ticks_since_eaten = 0;
                }
            } else if ticks > NIBBLE_AFTER && entity.random.next_float() < NIBBLE_CHANCE {
                effects.extend(eating_sound(entity));
                effects.push(Effect::ToTrackers(play::entity_event(entity.id, NIBBLE_EVENT)));
            }
        }
        if !targeting {
            fox::set_flag(&mut entity.data, FOX_CROUCHING, false);
            fox::set_flag(&mut entity.data, FOX_INTERESTED, false);
        }
    }
    let dead = !alive;
    if fox::has(&entity.data, FOX_SLEEPING) || dead {
        let living = &mut mob_mut(&mut entity.behavior).living;
        living.jumping = false;
        living.xxa = 0.0;
        living.zza = 0.0;
    }
}

fn eat(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    let Some(mut stack) = mouth(entity).cloned() else {
        return;
    };
    let left = super::super::consuming::finish_using(entity, &mut stack, place, effects);
    if left.is_empty() {
        mob_mut(&mut entity.behavior).equipment.set(EquipmentSlot::MainHand, Some(left));
        return;
    }
    set_item_slot(entity, EquipmentSlot::MainHand, Some(left), effects);
}

pub fn ai_step_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_fox(entity) || !fox::has(&entity.data, FOX_DEFENDING) {
        return;
    }
    if entity.random.next_float() < AGGRO_CHANCE {
        effects.extend(sound(entity, sound_id("minecraft:entity.fox.aggro"), 1.0, 1.0));
    }
}

pub fn tick_end(entity: &mut Entity, targeting: bool, level: &Level, level_random: &mut impl RandomSource, effects: &mut Vec<Effect>) {
    if !is_fox(entity) {
        return;
    }
    if !no_ai(&entity.data) {
        let in_water = entity.in_water();
        if in_water || targeting || level.is_thundering() {
            fox::set_flag(&mut entity.data, FOX_SLEEPING, false);
        }
        if in_water || fox::has(&entity.data, FOX_SLEEPING) {
            fox::set_flag(&mut entity.data, FOX_SITTING, false);
        }
        if fox::has(&entity.data, FOX_FACEPLANTED) && level_random.next_float() < FACEPLANT_DUST_CHANCE {
            let block = entity.body.block_position();
            effects.push(Effect::LevelEvent(destroyed_by(entity.silent()), block, i32::from(level.block(block).id())));
        }
    }
    let crouching = fox::has(&entity.data, FOX_CROUCHING);
    if let Some(fox) = fox_mut(entity) {
        fox.tick_crouch(crouching);
    }
}

pub fn can_hold(entity: &Entity, stack: &ItemStack) -> bool {
    let ticks = match state(entity).map(|mob| &mob.kind) {
        Some(MobKind::Fauna(Fauna::Fox(fox))) => fox.ticks_since_eaten,
        _ => return false,
    };
    match mouth(entity) {
        None => true,
        Some(held) => ticks > 0 && consumable_food(stack) && !consumable_food(held),
    }
}

pub fn pick_up(entity: &mut Entity, item: i32, stack: &ItemStack, effects: &mut Vec<Effect>) -> Option<()> {
    if !is_fox(entity) {
        return None;
    }
    if !can_hold(entity, stack) {
        return Some(());
    }
    if stack.count > 1 {
        effects.push(Effect::Loose(stack.copy_with_count(stack.count - 1), entity.body.position));
    }
    if let Some(held) = mouth(entity).cloned() {
        effects.extend(sound(entity, sound_id("minecraft:entity.fox.spit"), 1.0, 1.0));
        let [y_rot, x_rot] = entity.body.rotation;
        let look = calcite_ai::view_vector(x_rot, y_rot);
        let [x, y, z] = entity.body.position;
        effects.push(Effect::SpitOut(Box::new(held), [x + look[0], y + SPIT_HEIGHT, z + look[2]]));
    }
    effects.push(Effect::ThrownPickup(item));
    set_item_slot(entity, EquipmentSlot::MainHand, Some(stack.copy_with_count(1)), effects);
    mob_mut(&mut entity.behavior).equipment.set_guaranteed_drop(EquipmentSlot::MainHand);
    effects.push(Effect::Mouthed(item));
    if let Some(fox) = fox_mut(entity) {
        fox.ticks_since_eaten = 0;
    }
    Some(())
}

pub fn drop_mouth_item(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_fox(entity) {
        return;
    }
    if let Some(held) = mouth(entity).cloned() {
        effects.push(Effect::Drop(held));
        set_item_slot(entity, EquipmentSlot::MainHand, None, effects);
    }
}

fn item(name: &str) -> ItemStack {
    super::super::interact::stack_of(name)
}

fn mouth_item(random: &mut impl RandomSource) -> Option<ItemStack> {
    if random.next_float() >= MOUTH_CHANCE {
        return None;
    }
    let odds = random.next_float();
    let index = MOUTH_ODDS.iter().position(|limit| odds < *limit).unwrap_or(MOUTH_ODDS.len());
    if index == RABBIT_INDEX {
        return Some(item(if random.next_boolean() { RABBIT_FOOT } else { RABBIT_HIDE }));
    }
    Some(item(MOUTH_ITEMS[index]))
}

pub fn finalize(entity: &mut Entity, spawn: &Circumstances, random: &mut impl RandomSource, group: &mut Option<SpawnGroup>) {
    let snowy = super::super::sheep::in_biome_tag(fox::SNOW_FOX_BIOMES, spawn.biome);
    let (variant, baby) = match group {
        Some(SpawnGroup::Herd { variant, size }) => (*variant, *size >= BABY_GROUP),
        _ => {
            let variant = fox::biome_variant(snowy);
            *group = Some(SpawnGroup::Herd { variant, size: 0 });
            (variant, false)
        }
    };
    fox::set_variant(&mut entity.data, variant);
    if baby && let Some(ageable) = mob_mut(&mut entity.behavior).kind.ageable_mut() {
        ageable.set_age(&mut entity.data, BABY_AGE);
    }
    let Entity { data, behavior, .. } = &mut *entity;
    fox::set_target_goals(mob_mut(behavior), data);
    if let Some(stack) = mouth_item(random) {
        let mut ignored = Vec::new();
        set_item_slot(entity, EquipmentSlot::MainHand, Some(stack), &mut ignored);
    }
    if let Some(SpawnGroup::Herd { size, .. }) = group {
        *size += 1;
    }
    finalize_mob(entity, random);
}

pub fn clear_states(entity: &mut Entity) {
    if !is_fox(entity) {
        return;
    }
    for flag in [FOX_INTERESTED, FOX_CROUCHING, FOX_SITTING, FOX_SLEEPING, FOX_DEFENDING, FOX_FACEPLANTED] {
        fox::set_flag(&mut entity.data, flag, false);
    }
}

pub fn trust(entity: &mut Entity, uuid: u128) {
    if is_fox(entity) {
        fox::add_trusted(&mut entity.data, uuid);
    }
}

pub fn inherit_variant(child: &mut Entity, parent: &Entity) {
    if is_fox(child) {
        fox::set_variant(&mut child.data, fox::variant(&parent.data));
    }
}
