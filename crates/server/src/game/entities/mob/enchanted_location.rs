use calcite_data::{Disk, EntityEffect, LocationPart, SoundHolder, enchantment_attributes};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_loot::{Enchanted, EntityParams};
use calcite_random::LegacyRandom;

use super::{MobState, mob_mut};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vibration_source;
use crate::game::play::body::{Footstep, Place};
use crate::game::enchanted_conditions::enchantment_condition;
use crate::game::play::{Applied, LootCheck, Stance, enchanted_particles, loaded_block, location_holds, modifier_id};
use crate::world::predicate_checks::EnchantedUse;
use crate::game::sounds::sound_id;
use crate::world::{Level, World};

const AFFECTING_OFFSET: f32 = 0.500_001;
const TICKS_PER_SECOND: f64 = 20.0;

pub struct DiskPlacement {
    pub disk: &'static Disk,
    pub enchantment_level: i32,
    pub position: [f64; 3],
    pub source: crate::world::game_events::Source,
}

fn equipped(mob: &MobState) -> Vec<(EquipmentSlot, ItemStack)> {
    if mob.equipment.is_bare() {
        return Vec::new();
    }
    EquipmentSlot::VALUES.into_iter().filter_map(|slot| mob.equipment.get(slot).filter(|stack| !stack.is_empty()).map(|stack| (slot, stack.clone()))).collect()
}

pub(in crate::game::entities::mob) fn holds(entity: &Entity, (world, level): (&World, usize), requirement: &calcite_data::LocationCondition, activity: (i32, bool), random: &mut LegacyRandom) -> bool {
    let place = Place { world, level, size: entity.size() };
    let below = || loaded_block(&place, entity.body.on_pos_below(&place, AFFECTING_OFFSET));
    let loot = |json: &'static str, (enchantment_level, active): (i32, bool), random: &mut LegacyRandom| {
        let facts = calcite_loot::EntityFacts { dimension: Some(world.levels[level].name.clone()), ..super::loot_facts(entity, &world.levels[level]) };
        let this = EntityParams { this: facts, ..EntityParams::default() };
        let enchanted = EnchantedUse { enchantment: Enchanted { level: enchantment_level, active: Some(active) }, state: None };
        enchantment_condition(json).is_some_and(|condition| world.levels[level].enchanted_holds(condition, entity.body.position, &this, &enchanted, random))
    };
    location_holds(requirement, activity, &stance(entity, &below, &loot), random)
}

fn stance<'a>(entity: &Entity, below: &'a dyn Fn() -> Option<calcite_data::BlockState>, loot: LootCheck<'a>) -> Stance<'a> {
    let [x, _, z] = entity.body.delta.map(|axis| axis * TICKS_PER_SECOND);
    Stance {
        loot,
        on_ground: entity.body.on_ground,
        flying: super::gliding::fall_flying(entity),
        in_vehicle: entity.vehicle.is_some(),
        below,
        horizontal_speed_sqr: x * x + z * z,
        tick: entity.tick_count,
    }
}

#[inline]
pub fn tick_enchantments(entity: &mut Entity, (world, level): (&World, usize), random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    if mob_mut(&mut entity.behavior).equipment.is_bare() {
        return;
    }
    for (slot, stack) in equipped(mob_mut(&mut entity.behavior)) {
        for (enchantment, enchantment_level) in stack.enchantments_in(slot) {
            for effect in enchantment_attributes(enchantment).tick {
                if holds(entity, (world, level), &effect.requirement, (enchantment_level, false), random) {
                    apply_parts(entity, effect.parts, &Applied { slot, enchantment_level, became_active: false }, (&world.levels[level], random), effects);
                }
            }
        }
    }
}

pub fn changed_block(entity: &mut Entity, around: (&World, usize), random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    if !mob_mut(&mut entity.behavior).equipment.is_bare() {
        for (slot, stack) in equipped(mob_mut(&mut entity.behavior)) {
            run_in(entity, (slot, &stack), around, random, effects);
        }
    }
    super::hostile::sulfur_changed_block(entity, around, random, effects);
}

pub fn track_block_position(entity: &mut Entity, around: (&World, usize), random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    let pos = entity.body.block_position();
    let mob = mob_mut(&mut entity.behavior);
    if mob.located.last_pos() != Some(pos) {
        mob.located.set_last_pos(pos);
        changed_block(entity, around, random, effects);
    }
}

fn run_in(entity: &mut Entity, (slot, stack): (EquipmentSlot, &ItemStack), (world, level): (&World, usize), random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    for (enchantment, enchantment_level) in stack.enchantments_in(slot) {
        for effect in enchantment_attributes(enchantment).location_changed {
            let was_active = mob_mut(&mut entity.behavior).located.is_active(slot, enchantment, effect.key);
            if holds(entity, (world, level), &effect.requirement, (enchantment_level, was_active), random) {
                if !was_active {
                    mob_mut(&mut entity.behavior).located.activate(slot, enchantment, effect.key);
                }
                apply_parts(entity, effect.parts, &Applied { slot, enchantment_level, became_active: !was_active }, (&world.levels[level], random), effects);
            } else if mob_mut(&mut entity.behavior).located.deactivate(slot, enchantment, effect.key) {
                deactivate_parts(mob_mut(&mut entity.behavior), effect.parts, slot);
            }
        }
    }
}

pub fn relocate_equipment(entity: &mut Entity, changed: &[(EquipmentSlot, Option<ItemStack>)], around: (&World, usize), random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    for (slot, previous) in changed {
        if let Some(previous) = previous.as_ref().filter(|stack| !stack.is_empty()) {
            stop_effects_of(mob_mut(&mut entity.behavior), *slot, previous);
        }
    }
    for (slot, _) in changed {
        let current = mob_mut(&mut entity.behavior).equipment.get(*slot).filter(|stack| !stack.is_empty() && !stack.is_broken()).cloned();
        if let Some(current) = current {
            run_in(entity, (*slot, &current), around, random, effects);
        }
    }
}

pub(super) fn stop_effects_of(mob: &mut MobState, slot: EquipmentSlot, stack: &ItemStack) {
    for (enchantment, _) in stack.enchantments_in(slot) {
        let parts = enchantment_attributes(enchantment).location_changed;
        for index in mob.located.take(slot, enchantment) {
            deactivate_parts(mob, parts[index].parts, slot);
        }
    }
}

pub(in crate::game::entities::mob) fn deactivate_parts(mob: &mut MobState, parts: &[LocationPart], slot: EquipmentSlot) {
    for part in parts {
        if let LocationPart::Attribute(effect) = part {
            mob.living.attributes.remove_modifier(effect.attribute, &modifier_id(effect.id, slot));
        }
    }
}

pub(in crate::game::entities::mob) fn apply_parts(entity: &mut Entity, parts: &'static [LocationPart], applied: &Applied, (place, random): (&Level, &mut LegacyRandom), effects: &mut Vec<Effect>) {
    for part in parts {
        match part {
            LocationPart::Attribute(effect) if applied.became_active => {
                let amount = f64::from(effect.amount.calculate(applied.enchantment_level));
                let id = modifier_id(effect.id, applied.slot);
                mob_mut(&mut entity.behavior).living.attributes.replace_modifier(effect.attribute, &id, amount, effect.operation);
            }
            LocationPart::Attribute(_) => {}
            LocationPart::Entity(effect) => apply_effect(entity, effect, applied, (place, random), effects),
        }
    }
}

fn apply_effect(entity: &mut Entity, effect: &'static EntityEffect, applied: &Applied, (place, random): (&Level, &mut LegacyRandom), effects: &mut Vec<Effect>) {
    match effect {
        EntityEffect::ItemDamage(amount) => super::wear::hurt_and_break(entity, (applied.slot, amount.calculate(applied.enchantment_level) as i32), (place, random), effects),
        EntityEffect::Particles(spawn) => {
            let size = entity.size();
            let (position, packet) = enchanted_particles(spawn, (entity.body.position, [size.width, size.height], entity.body.delta), &mut entity.random);
            effects.push(Effect::Nearby(packet, position));
        }
        EntityEffect::Sound { sounds, volume, pitch } if !entity.silent() && !sounds.is_empty() => {
            let index = (applied.enchantment_level - 1).clamp(0, sounds.len() as i32 - 1) as usize;
            let SoundHolder::Registered(name) = sounds[index] else {
                effects.push(Effect::Enchanted(effect, applied.enchantment_level, applied.slot));
                return;
            };
            let volume = volume.sample(&mut entity.random);
            let pitch = pitch.sample(&mut entity.random);
            let source = mob_mut(&mut entity.behavior).sound_source();
            effects.push(Effect::Sound(Footstep { sound: sound_id(name).into(), volume, pitch, position: entity.body.position }, source));
        }
        EntityEffect::Disk(disk) => effects.push(Effect::Disk(Box::new(DiskPlacement {
            disk,
            enchantment_level: applied.enchantment_level,
            position: entity.body.position,
            source: vibration_source(entity),
        }))),
        EntityEffect::Sound { .. } => {}
        other => effects.push(Effect::Enchanted(other, applied.enchantment_level, applied.slot)),
    }
}
