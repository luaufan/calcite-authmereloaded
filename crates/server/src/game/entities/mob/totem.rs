use calcite_data::damage_tags::BYPASSES_INVULNERABILITY;
use calcite_items::{ConsumeEffect, EffectSet, EquipmentSlot, ItemStack, registry_tag};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::living::set_health;
use super::{add_effect, mob_mut, remove_all_effects, remove_effect};
use crate::game::entities::entity::Entity;
use crate::game::entities::Scatter;
use crate::game::entities::HeldStep;
use crate::game::entities::tick::Effect;
use crate::game::play::{DamageSource, EffectInstance, held_sound};

const HANDS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::OffHand];
const MOB_EFFECTS: &str = "minecraft:mob_effect";
const PROTECTED_EVENT: u8 = 35;
const SAVED_HEALTH: f32 = 1.0;
const BLOCK_CENTER: f64 = 0.5;

pub fn check_totem_death_protection(entity: &mut Entity, source: &DamageSource, effects: &mut Vec<Effect>) -> bool {
    if source.is(BYPASSES_INVULNERABILITY) {
        return false;
    }
    let Some(protection) = take_death_protection(entity) else {
        return false;
    };
    let mob = mob_mut(&mut entity.behavior);
    set_health(&mut entity.data, &mob.living, SAVED_HEALTH);
    for effect in protection.death_effects().into_iter().flatten() {
        apply_consume_effect(entity, effect, effects);
    }
    effects.push(Effect::ToTrackers(play::entity_event(entity.id, PROTECTED_EVENT)));
    true
}

fn take_death_protection(entity: &mut Entity) -> Option<ItemStack> {
    let equipment = &mut mob_mut(&mut entity.behavior).equipment;
    for slot in HANDS {
        let Some(stack) = equipment.get(slot).filter(|stack| stack.death_effects().is_some()) else {
            continue;
        };
        let protection = stack.clone();
        let mut left = protection.clone();
        left.count -= 1;
        equipment.set(slot, Some(left));
        return Some(protection);
    }
    None
}

pub(super) fn apply_consume_effect(entity: &mut Entity, effect: ConsumeEffect, effects: &mut Vec<Effect>) {
    match effect {
        ConsumeEffect::ApplyEffects { effects: added, probability } => {
            if entity.random.next_float() >= probability {
                return;
            }
            for instance in added {
                add_effect(entity, EffectInstance::from_value(instance).without_hidden(), effects);
            }
        }
        ConsumeEffect::RemoveEffects(set) => {
            let removed = match set {
                EffectSet::Tag(tag) => registry_tag(MOB_EFFECTS, tag).unwrap_or_default(),
                EffectSet::Direct(removed) => removed,
            };
            for id in removed {
                remove_effect(entity, id as usize, effects);
            }
        }
        ConsumeEffect::ClearAllEffects => {
            remove_all_effects(entity, effects);
        }
        ConsumeEffect::PlaySound(sound) => {
            let position = entity.body.position.map(|axis| axis.floor() + BLOCK_CENTER);
            let source = mob_mut(&mut entity.behavior).sound_source();
            effects.push(HeldStep { sound: held_sound(sound), volume: 1.0, pitch: 1.0, position }.effect(source));
        }
        ConsumeEffect::TeleportRandomly { diameter, directional } => effects.push(Effect::Scatter(Scatter { diameter, directional })),
    }
}
