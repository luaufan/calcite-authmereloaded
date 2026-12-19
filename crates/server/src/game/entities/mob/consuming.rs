use calcite_items::{ConsumeListener, EquipmentSlot, ItemStack, SoundRef};
use calcite_random::RandomSource;

use super::hurt::Place;
use super::using::{flags, is_using, set_flags, stop_using, used_hand};
use super::{MobKind, add_effect, mob_mut, set_item_slot};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::game_event;
use crate::game::entities::projectile::brew;
use crate::game::entities::tick::Effect;
use crate::game::play::{DamageSource, EffectInstance};
use calcite_data::damage_type_ids::MAGIC;
use crate::game::play::body::Footstep;
use crate::game::play::vibrations::ITEM_INTERACT_FINISH;
use calcite_data::effect_ids::BAD_OMEN;
use crate::game::play::item_use::{KineticTick, consume_volume_and_pitch, food_pitch, use_duration, uses_on_release};

const TICK_PARTICLES: i32 = 5;
const FINISH_PARTICLES: i32 = 16;
const PARTICLE_DRAWS: i32 = 4;
const OMEN_DURATION: i32 = 120000;
const SOUND_EVENTS: &str = "minecraft:sound_event";
const DRINK_EVENT: &str = "minecraft:drink";
const EAT_EVENT: &str = "minecraft:eat";

fn consume_sound(kind: &MobKind, stack: &ItemStack, own: Option<SoundRef<'_>>) -> Option<Option<u32>> {
    if let MobKind::Trader(_) = kind {
        return Some(Some(super::wandering_trader::consume_sound(stack)));
    }
    own.map(registered)
}

fn registered(sound: SoundRef<'_>) -> Option<u32> {
    match sound {
        SoundRef::Registered(id) => Some(id),
        SoundRef::Direct(name, _) => calcite_data::registry(SOUND_EVENTS)?.id_of(name).map(|id| id as u32),
    }
}

fn apply_consume_listeners(entity: &mut Entity, used: &ItemStack, sound: Option<SoundRef<'_>>, place: &Place, effects: &mut Vec<Effect>) {
    for listener in used.consume_listeners() {
        match listener {
            ConsumeListener::Food => {
                let Some(sound) = sound else {
                    continue;
                };
                let pitch = food_pitch(&mut entity.random);
                if let Some(sound) = registered(sound).filter(|_| !entity.data.boolean(SILENT)) {
                    let source = mob_mut(&mut entity.behavior).sound_source();
                    effects.push(Effect::Sound(Footstep { sound: sound.into(), volume: 1.0, pitch, position: entity.body.position }, source));
                }
            }
            ConsumeListener::Potion => {
                let scale = used.potion_duration_scale();
                for instance in brew(used.potion_contents()).effects {
                    if calcite_data::mob_effects()[instance.effect].instantaneous {
                        let source = DamageSource::of(MAGIC.get());
                        super::apply_instant_effect(entity, instance.effect, (instance.amplifier, 1.0), &source, place, effects);
                    } else {
                        add_effect(entity, instance.with_scaled_duration(scale), effects);
                    }
                }
            }
            ConsumeListener::Stew => {
                for entry in used.suspicious_stew_effects().unwrap_or_default() {
                    add_effect(entity, EffectInstance::new(entry.effect as usize, entry.duration, 0, false, true), effects);
                }
            }
            ConsumeListener::OminousBottle => {
                let amplifier = used.ominous_bottle_amplifier().unwrap_or_default();
                let mut omen = EffectInstance::new(BAD_OMEN, OMEN_DURATION, amplifier, false, false);
                omen.show_icon = true;
                add_effect(entity, omen, effects);
            }
        }
    }
}

fn emit_consume_effects(entity: &mut Entity, stack: &ItemStack, particles: i32, effects: &mut Vec<Effect>) {
    let Some(consumable) = stack.consumable() else {
        return;
    };
    if consumable.has_consume_particles {
        for _ in 0..particles * PARTICLE_DRAWS {
            entity.random.next_float();
        }
    }
    let mob = mob_mut(&mut entity.behavior);
    let Some(sound) = consume_sound(&mob.kind, stack, consumable.sound) else {
        return;
    };
    let (volume, pitch) = consume_volume_and_pitch(consumable.drinks(), &mut entity.random);
    let Some(sound) = sound.filter(|_| !entity.data.boolean(SILENT)) else {
        return;
    };
    let mob = mob_mut(&mut entity.behavior);
    effects.push(Effect::Sound(Footstep { sound: sound.into(), volume, pitch, position: entity.body.position }, mob.sound_source()));
}

pub(super) fn finish_using(entity: &mut Entity, stack: &mut ItemStack, place: &Place, effects: &mut Vec<Effect>) -> ItemStack {
    let before = stack.clone();
    let Some(consumable) = before.consumable() else {
        return stack.clone();
    };
    emit_consume_effects(entity, &before, FINISH_PARTICLES, effects);
    apply_consume_listeners(entity, &before, consumable.sound, place, effects);
    for effect in consumable.consume_effects() {
        super::totem::apply_consume_effect(entity, effect, effects);
    }
    let drinks = consumable.drinks();
    effects.push(game_event(entity, if drinks { DRINK_EVENT } else { EAT_EVENT }));
    stack.consume(1, false);
    match before.use_remainder() {
        Some(remainder) if stack.is_empty() => remainder,
        _ => stack.clone(),
    }
}

pub fn tick_item_use(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) -> Option<KineticTick> {
    let current = flags(&entity.data);
    if !is_using(current) {
        return None;
    }
    let slot = used_hand(current);
    let mob = mob_mut(&mut entity.behavior);
    let held = mob.equipment.get(slot).cloned().filter(|held| !held.is_empty());
    let Some(held) = held.filter(|held| mob.living.using.as_ref().is_some_and(|use_of| use_of.item.item == held.item)) else {
        let mut cleared = current;
        let vibrates = stop_using(&mut mob.living.using, &mut cleared);
        set_flags(&mut entity.data, cleared);
        finished_using(entity, vibrates, effects);
        return None;
    };
    let remaining = mob.living.using.as_ref().map_or(0, |use_of| use_of.remaining);
    if held.consumable().is_some_and(|consumable| consumable.should_emit_particles_and_sounds(remaining)) {
        emit_consume_effects(entity, &held, TICK_PARTICLES, effects);
    }
    let charge = held.is_kinetic_weapon().then(|| KineticTick { ticks_used: use_duration(&held) - remaining, slot });
    if charge.is_none() {
        effects.extend(super::raider::crossbow_use_tick(entity, slot, remaining));
    }
    let mob = mob_mut(&mut entity.behavior);
    let use_of = mob.living.using.as_mut()?;
    use_of.item = held.clone();
    use_of.remaining = remaining - 1;
    if use_of.remaining != 0 || uses_on_release(&held) {
        return charge;
    }
    complete_using(entity, slot, held, place, effects);
    charge
}

fn complete_using(entity: &mut Entity, slot: EquipmentSlot, held: ItemStack, place: &Place, effects: &mut Vec<Effect>) {
    let mut used = held.clone();
    let result = finish_using(entity, &mut used, place, effects);
    match used.is_empty() && !result.is_empty() {
        true => set_item_slot(entity, slot, Some(result), effects),
        false => {
            mob_mut(&mut entity.behavior).equipment.set(slot, Some(result));
        }
    }
    let mob = mob_mut(&mut entity.behavior);
    if let Some(use_of) = mob.living.using.as_mut() {
        use_of.item = used;
    }
    let mut current = flags(&entity.data);
    let vibrates = stop_using(&mut mob.living.using, &mut current);
    set_flags(&mut entity.data, current);
    finished_using(entity, vibrates, effects);
}

pub(super) fn finished_using(entity: &Entity, vibrates: bool, effects: &mut Vec<Effect>) {
    if vibrates {
        effects.push(game_event(entity, ITEM_INTERACT_FINISH));
    }
}
