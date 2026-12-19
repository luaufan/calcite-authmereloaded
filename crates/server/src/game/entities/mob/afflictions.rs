use calcite_data::damage_type_ids::{MAGIC, WITHER};
use calcite_data::effect_ids::{FREEZING, GLOWING, INFESTED, OOZING, POISON, REGENERATION, WEAKNESS, WITHER as WITHER_EFFECT};
use calcite_data::entity_data_ids::{LIVING_ENTITY_DATA_EFFECT_AMBIENCE_ID, LIVING_ENTITY_DATA_EFFECT_PARTICLES};
use calcite_data::{EffectKind, data_serializers, mob_effects};
use calcite_protocol::play::{self, EntityValue, Particle};

use super::hurt::{Place, hurt, in_entity_tag};
use super::living::{health, set_health};
use super::{MobKind, mob_mut};
use super::tick::refresh_attributes;
use crate::game::effect_rules::{
    EffectLook, UPDATE_INTERVAL, add_modifiers, effect_look, harm_amount, heal_amount, heals, instant_harm_amount, instant_heal_amount, remove_modifiers,
    should_apply, started_absorption, tick_time,
};
use crate::game::entities::data::{GLOWING_FLAG, INVISIBLE_FLAG, SynchedData, TICKS_FROZEN};
use crate::game::freezing::{EFFECT_FREEZE_TICKS, frozen_for};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::play::{Added, DamageSource, EffectInstance};

const IMMUNE_TO_INFESTED: &str = "minecraft:immune_to_infested";
const IMMUNE_TO_FREEZING: &str = "minecraft:immune_to_freezing";
const IMMUNE_TO_OOZING: &str = "minecraft:immune_to_oozing";
const IMMUNE_TO_REGENERATION: &str = "minecraft:immune_to_regeneration";
const IMMUNE_TO_POISON: &str = "minecraft:immune_to_poison";
const IMMUNE_TO_WITHER: &str = "minecraft:immune_to_wither";
const IMMUNE_TO_WEAKNESS: &str = "minecraft:immune_to_weakness";
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

pub fn can_be_affected(kind: usize, effect: usize) -> bool {
    let immunity = match effect {
        INFESTED => IMMUNE_TO_INFESTED,
        FREEZING => IMMUNE_TO_FREEZING,
        OOZING => IMMUNE_TO_OOZING,
        REGENERATION => IMMUNE_TO_REGENERATION,
        POISON => IMMUNE_TO_POISON,
        WITHER_EFFECT => IMMUNE_TO_WITHER,
        WEAKNESS => IMMUNE_TO_WEAKNESS,
        _ => return true,
    };
    !in_entity_tag(kind, immunity)
}

fn to_riders(packet: Vec<u8>) -> Effect {
    Effect::ToPlayerPassengers(packet)
}

pub fn add_effect(entity: &mut Entity, instance: EffectInstance, effects: &mut Vec<Effect>) -> bool {
    if super::hostile::is_wither(entity) || super::dragon::is_dragon(entity) || !can_be_affected(entity.kind, instance.effect) {
        return false;
    }
    let id = entity.id;
    let position = entity.body.position;
    let silent = entity.silent();
    let mob = mob_mut(&mut entity.behavior);
    let living = &mut mob.living;
    let effect = instance.effect;
    let changed = match living.effects.add(instance.clone()) {
        Added::New => {
            living.effects_dirty = true;
            add_modifiers(&mut living.attributes, effect, instance.amplifier);
            effects.push(to_riders(crate::game::effect_rules::update_packet(id, &instance, false)));
            if let Some(name) = mob_effects()[effect].sound.filter(|_| !silent) {
                let sound = super::voice::sound_id(name);
                let step = Footstep { sound: sound.into(), volume: SOUND_VOLUME, pitch: SOUND_PITCH, position };
                effects.push(Effect::Sound(step, mob.sound_source()));
            }
            true
        }
        Added::Updated(false) => false,
        Added::Updated(true) => {
            let updated = living.effects.get(effect).cloned().expect("an updated effect stays active");
            on_effect_updated(entity, &updated, true, effects);
            true
        }
    };
    if mob_effects()[effect].kind == EffectKind::Absorption {
        let living = &mut mob_mut(&mut entity.behavior).living;
        let absorption = started_absorption(living.absorption, instance.amplifier);
        living.set_absorption(absorption);
    }
    changed
}

fn on_effect_updated(entity: &mut Entity, instance: &EffectInstance, refresh: bool, effects: &mut Vec<Effect>) {
    let id = entity.id;
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.effects_dirty = true;
    if refresh {
        remove_modifiers(&mut living.attributes, instance.effect);
        add_modifiers(&mut living.attributes, instance.effect, instance.amplifier);
        refresh_attributes(entity);
    }
    effects.push(to_riders(crate::game::effect_rules::update_packet(id, instance, false)));
}

fn on_effects_removed(entity: &mut Entity, removed: &[EffectInstance], effects: &mut Vec<Effect>) {
    let id = entity.id;
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.effects_dirty = true;
    for instance in removed {
        remove_modifiers(&mut living.attributes, instance.effect);
    }
    refresh_attributes(entity);
    for instance in removed {
        effects.push(to_riders(play::remove_mob_effect(id, instance.effect as i32)));
    }
}

pub fn remove_effect(entity: &mut Entity, effect: usize, effects: &mut Vec<Effect>) -> bool {
    match mob_mut(&mut entity.behavior).living.effects.remove(effect) {
        Some(removed) => {
            on_effects_removed(entity, &[removed], effects);
            true
        }
        None => false,
    }
}

pub fn remove_all_effects(entity: &mut Entity, effects: &mut Vec<Effect>) -> bool {
    let living = &mut mob_mut(&mut entity.behavior).living;
    if living.effects.is_empty() {
        return false;
    }
    let removed = living.effects.take_all();
    on_effects_removed(entity, &removed, effects);
    true
}

pub fn tick_effects(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    for effect in mob_mut(&mut entity.behavior).living.effects.ids() {
        let Some(instance) = mob_mut(&mut entity.behavior).living.effects.get(effect).cloned() else {
            continue;
        };
        let before = mob_mut(&mut entity.behavior).living.effects.ids();
        let kept = tick_effect(entity, instance, place, effects);
        let reshaped = mob_mut(&mut entity.behavior).living.effects.ids() != before;
        if reshaped && !kept {
            break;
        }
        if !kept {
            if let Some(removed) = mob_mut(&mut entity.behavior).living.effects.remove(effect) {
                on_effects_removed(entity, &[removed], effects);
            }
        } else if let Some(instance) = mob_mut(&mut entity.behavior).living.effects.get(effect)
            && instance.duration % UPDATE_INTERVAL == 0
        {
            let instance = instance.clone();
            on_effect_updated(entity, &instance, false, effects);
        }
        if reshaped {
            break;
        }
    }
}

fn tick_effect(entity: &mut Entity, instance: EffectInstance, place: &Place, effects: &mut Vec<Effect>) -> bool {
    if !instance.has_remaining_duration() {
        return false;
    }
    let definition = &mob_effects()[instance.effect];
    let tick_count = tick_time(&instance, entity.tick_count);
    if should_apply(definition, tick_count, instance.amplifier) && !apply_effect_tick(entity, definition.kind, instance.amplifier, place, effects) {
        return false;
    }
    let living = &mut mob_mut(&mut entity.behavior).living;
    let Some(current) = living.effects.get_mut(instance.effect) else {
        return false;
    };
    current.tick_down();
    if current.downgrade() {
        let downgraded = current.clone();
        on_effect_updated(entity, &downgraded, true, effects);
    }
    mob_mut(&mut entity.behavior)
        .living
        .effects
        .get(instance.effect)
        .is_some_and(EffectInstance::has_remaining_duration)
}

pub fn apply_instant_effect(entity: &mut Entity, effect: usize, (amplifier, scale): (i32, f64), source: &DamageSource, place: &Place, effects: &mut Vec<Effect>) {
    let kind = mob_effects()[effect].kind;
    match kind {
        EffectKind::Heal | EffectKind::Harm if heals(kind, entity.kind) => heal(entity, instant_heal_amount(amplifier, scale)),
        EffectKind::Heal | EffectKind::Harm => {
            hurt(entity, source, instant_harm_amount(amplifier, scale), place, effects);
        }
        _ => {
            apply_effect_tick(entity, kind, amplifier, place, effects);
        }
    }
}

fn apply_effect_tick(entity: &mut Entity, kind: EffectKind, amplifier: i32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    match kind {
        EffectKind::Regeneration => {
            if health(&entity.data) < mob_mut(&mut entity.behavior).living.max_health() {
                heal(entity, 1.0);
            }
        }
        EffectKind::Poison => {
            if health(&entity.data) > 1.0 {
                hurt(entity, &DamageSource::of(MAGIC.get()), 1.0, place, effects);
            }
        }
        EffectKind::Wither => {
            hurt(entity, &DamageSource::of(WITHER.get()), 1.0, place, effects);
        }
        EffectKind::Heal | EffectKind::Harm => {
            if heals(kind, entity.kind) {
                heal(entity, heal_amount(amplifier));
            } else {
                hurt(entity, &DamageSource::of(MAGIC.get()), harm_amount(amplifier), place, effects);
            }
        }
        EffectKind::Absorption => return mob_mut(&mut entity.behavior).living.absorption > 0.0,
        EffectKind::Freezing if entity.can_freeze() => {
            let frozen = entity.data.int(TICKS_FROZEN);
            entity.data.set(TICKS_FROZEN, EntityValue::Int(frozen_for(frozen, EFFECT_FREEZE_TICKS)));
        }
        _ => {}
    }
    true
}

pub fn heal(entity: &mut Entity, amount: f32) {
    let current = health(&entity.data);
    if current > 0.0 {
        let Entity { data, behavior, .. } = entity;
        set_health(data, &mob_mut(behavior).living, current + amount);
    }
}

pub fn update_dirty_effects(entity: &mut Entity) {
    let Entity { data, behavior, glowing_tag, .. } = entity;
    if !mob_mut(behavior).living.effects_dirty {
        return;
    }
    if let MobKind::ArmorStand(stand) = &mob_mut(behavior).kind {
        let invisible = stand.invisible();
        data.set_flag(INVISIBLE_FLAG, invisible);
        let living = &mut mob_mut(behavior).living;
        update_glowing(data, *glowing_tag, living.effects.has(GLOWING));
        living.effects_dirty = false;
        return;
    }
    let living = &mut mob_mut(behavior).living;
    let EffectLook { particles, ambient, invisible, glowing } = effect_look(&living.effects);
    if living.effects.is_empty() {
        data.set(LIVING_ENTITY_DATA_EFFECT_PARTICLES, particle_value(particles));
        data.set_flag(INVISIBLE_FLAG, false);
    } else {
        data.set_flag(INVISIBLE_FLAG, invisible);
        data.set(LIVING_ENTITY_DATA_EFFECT_PARTICLES, particle_value(particles));
        data.set(LIVING_ENTITY_DATA_EFFECT_AMBIENCE_ID, EntityValue::Bool(ambient));
    }
    update_glowing(data, *glowing_tag, glowing);
    living.effects_dirty = false;
}

fn update_glowing(data: &mut SynchedData, tagged: bool, glowing_effect: bool) {
    let glowing = glowing_effect || tagged;
    if data.flag(GLOWING_FLAG) != glowing {
        data.set_flag(GLOWING_FLAG, glowing);
    }
}

fn particle_value(particles: Vec<Particle>) -> EntityValue {
    if particles.is_empty() {
        EntityValue::Empty(i32::from(data_serializers::PARTICLES))
    } else {
        EntityValue::Particles(particles)
    }
}
