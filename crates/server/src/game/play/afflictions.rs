use calcite_data::damage_type_ids::{MAGIC, WITHER};
use calcite_data::effect_ids::{LEVITATION, MINING_FATIGUE, REGENERATION};
use calcite_data::{EffectKind, MobEffectDefinition, mob_effects};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::PlayListener;
use super::advancements::Broadcast;
use super::combat::{Arena, DamageSource};
use super::effects::EffectInstance;
use super::sight::Signal;
use crate::game::entities::mob::can_be_affected;
use crate::game::entities::player_kind;
use crate::game::effect_rules::{
    UPDATE_INTERVAL, add_modifiers, harm_amount, heal_amount, heals, instant_harm_amount, instant_heal_amount, remove_modifiers,
    should_apply, started_absorption, tick_time, update_packet,
};
use crate::game::freezing::EFFECT_FREEZE_TICKS;
use crate::game::send;
use crate::game::sounds::{PLAYERS, PlacedSound, SoundEvent, sound_packet};

const HUNGER_EXHAUSTION: f32 = 0.005;
const SUPPORT_ENDING: i32 = 2399;
const SUPPORT_BASE: i32 = 100;
const SUPPORT_MAX: i32 = 2400;
const SATURATION_MODIFIER: f32 = 1.0;

impl PlayListener {
    pub fn add_effect(&mut self, instance: EffectInstance, arena: &mut Arena) -> bool {
        self.add_effect_from(instance, None, arena)
    }

    pub fn add_effect_from(&mut self, instance: EffectInstance, source: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) -> bool {
        if !can_be_affected(player_kind(), instance.effect) {
            return false;
        }
        self.add_effect_heard(instance, source, arena, true)
    }

    pub(super) fn restore_effects(&mut self, kept: Vec<EffectInstance>, restored_id: i32, arena: &mut Arena) {
        let own_id = std::mem::replace(&mut self.entity_id, restored_id);
        self.movement.body.put_quietly([0.0; 3]);
        self.levitation_start = None;
        for instance in kept {
            self.add_effect_heard(instance, None, arena, false);
        }
        self.entity_id = own_id;
    }

    fn add_effect_heard(&mut self, instance: EffectInstance, source: Option<&calcite_loot::EntityFacts>, arena: &mut Arena, heard: bool) -> bool {
        if !can_be_affected(player_kind(), instance.effect) {
            return false;
        }
        self.stir();
        let effect = instance.effect;
        let amplifier = instance.amplifier;
        let changed = match self.effects.get_mut(effect) {
            None => {
                self.effects.insert(instance.clone());
                self.on_effect_added(&instance, source, arena);
                self.play_effect_sound(effect, arena, heard);
                true
            }
            Some(existing) => {
                let changed = existing.update(&instance);
                let updated = existing.clone();
                if changed {
                    self.on_effect_updated(&updated, true, source, arena);
                }
                changed
            }
        };
        if mob_effects()[effect].kind == EffectKind::Absorption {
            self.set_absorption(started_absorption(self.entity_data.absorption(), amplifier));
        }
        changed
    }

    pub fn receive_axolotl_support(&mut self, axolotl: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        let previous = self.effects.get(REGENERATION).map(|regeneration| (regeneration.is_infinite(), regeneration.duration));
        if previous.is_none_or(|(infinite, duration)| !infinite && duration <= SUPPORT_ENDING) {
            let duration = SUPPORT_MAX.min(SUPPORT_BASE + previous.map_or(0, |(_, duration)| duration));
            self.add_effect_from(EffectInstance::new(REGENERATION, duration, 0, false, true), axolotl, arena);
        }
        self.remove_effect(MINING_FATIGUE, arena);
    }

    pub fn remove_effect(&mut self, effect: usize, arena: &mut Arena) -> bool {
        match self.effects.remove(effect) {
            Some(removed) => {
                self.on_effects_removed(&[removed], arena);
                true
            }
            None => false,
        }
    }

    pub fn remove_all_effects(&mut self, arena: &mut Arena) -> bool {
        if self.effects.is_empty() {
            return false;
        }
        let removed = self.effects.take_all();
        self.on_effects_removed(&removed, arena);
        true
    }

    fn update_packet(&self, instance: &EffectInstance, blend: bool) -> Vec<u8> {
        update_packet(self.entity_id, instance, blend)
    }

    fn on_effect_added(&mut self, instance: &EffectInstance, source: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        self.entity_data.mark_effects_dirty();
        add_modifiers(&mut self.attributes, instance.effect, instance.amplifier);
        send(arena.commands, self.update_packet(instance, true));
        if instance.effect == LEVITATION {
            self.levitation_start = Some((self.movement.body.position, self.timers.age as i32));
        }
        self.trigger_effects_changed(source, arena);
    }

    fn trigger_effects_changed(&mut self, source: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        let effects = self.effects.loot_facts();
        let level = &arena.shared.world.levels[self.level];
        let origin = self.movement.body.position;
        self.trigger(arena, |advancements, rewards| advancements.effects_changed(&effects, source.map(|facts| (facts, origin, level)), rewards));
    }

    fn on_effect_updated(&mut self, instance: &EffectInstance, refresh: bool, source: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        self.entity_data.mark_effects_dirty();
        if refresh {
            remove_modifiers(&mut self.attributes, instance.effect);
            add_modifiers(&mut self.attributes, instance.effect, instance.amplifier);
            self.refresh_dirty_attributes();
        }
        send(arena.commands, self.update_packet(instance, false));
        self.trigger_effects_changed(source, arena);
    }

    fn on_effects_removed(&mut self, removed: &[EffectInstance], arena: &mut Arena) {
        self.entity_data.mark_effects_dirty();
        for instance in removed {
            remove_modifiers(&mut self.attributes, instance.effect);
        }
        self.refresh_dirty_attributes();
        for instance in removed {
            send(arena.commands, play::remove_mob_effect(self.entity_id, instance.effect as i32));
            if instance.effect == LEVITATION {
                self.levitation_start = None;
            }
        }
        self.trigger_effects_changed(None, arena);
    }

    fn play_effect_sound(&mut self, effect: usize, arena: &Arena, heard: bool) {
        let Some(name) = mob_effects()[effect].sound.filter(|_| !self.entity_data.silent()) else {
            return;
        };
        let event = SoundEvent { name, source: PLAYERS };
        let position = self.movement.body.position;
        let seed = arena.shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let packet = sound_packet(&event, position, 1.0, 1.0, seed);
        if heard {
            send(arena.commands, packet.clone());
        }
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range: None,
            level: self.level,
            position,
            volume: 1.0,
            packet,
        })));
    }

    pub fn effect(&self, effect: usize) -> Option<&EffectInstance> {
        self.effects.get(effect)
    }

    pub fn active_effect_packets(&self) -> Vec<Vec<u8>> {
        self.effects
            .iter()
            .map(|instance| self.update_packet(instance, false))
            .collect()
    }

    pub(super) fn tick_effects(&mut self, arena: &mut Arena) {
        for effect in self.effects.ids() {
            let Some(instance) = self.effects.get(effect) else {
                continue;
            };
            let before = self.effects.ids();
            let kept = self.tick_effect(instance.clone(), arena);
            let reshaped = self.effects.ids() != before;
            if reshaped && !kept {
                break;
            }
            if !kept {
                if let Some(removed) = self.effects.remove(effect) {
                    self.on_effects_removed(&[removed], arena);
                }
            } else if let Some(instance) = self.effects.get(effect)
                && instance.duration % UPDATE_INTERVAL == 0
            {
                let instance = instance.clone();
                self.on_effect_updated(&instance, false, None, arena);
            }
            if reshaped {
                break;
            }
        }
    }

    fn tick_effect(&mut self, instance: EffectInstance, arena: &mut Arena) -> bool {
        if !instance.has_remaining_duration() {
            return false;
        }
        let definition = &mob_effects()[instance.effect];
        let tick_count = tick_time(&instance, self.timers.age as i32);
        if should_apply(definition, tick_count, instance.amplifier) && !self.apply_effect_tick(definition, instance.amplifier, arena) {
            return false;
        }
        let Some(current) = self.effects.get_mut(instance.effect) else {
            return false;
        };
        current.tick_down();
        if current.downgrade() {
            let downgraded = current.clone();
            self.on_effect_updated(&downgraded, true, None, arena);
        }
        self.effects
            .get(instance.effect)
            .is_some_and(EffectInstance::has_remaining_duration)
    }

    fn apply_effect_tick(&mut self, definition: &MobEffectDefinition, amplifier: i32, arena: &mut Arena) -> bool {
        match definition.kind {
            EffectKind::Regeneration => {
                if self.entity_data.health() < self.max_health() {
                    self.heal(1.0);
                }
            }
            EffectKind::Poison => {
                if self.entity_data.health() > 1.0 {
                    self.hurt(&DamageSource::of(MAGIC.get()), 1.0, arena);
                }
            }
            EffectKind::Wither => {
                self.hurt(&DamageSource::of(WITHER.get()), 1.0, arena);
            }
            EffectKind::Heal | EffectKind::Harm if heals(definition.kind, player_kind()) => self.heal(heal_amount(amplifier)),
            EffectKind::Heal | EffectKind::Harm => {
                self.hurt(&DamageSource::of(MAGIC.get()), harm_amount(amplifier), arena);
            }
            EffectKind::Hunger => {
                let exhaustion = HUNGER_EXHAUSTION * (amplifier + 1) as f32;
                self.food.cause_exhaustion(exhaustion, self.abilities.invulnerable());
            }
            EffectKind::Saturation => self.food.eat(amplifier + 1, SATURATION_MODIFIER),
            EffectKind::Absorption => return self.entity_data.absorption() > 0.0,
            EffectKind::BadOmen => return !self.bad_omen_turns(amplifier, arena),
            EffectKind::RaidOmen => return !self.raid_omen_ends(amplifier, arena.commands),
            EffectKind::Freezing => self.freeze_for_ticks(EFFECT_FREEZE_TICKS),
            _ => {}
        }
        true
    }

    pub fn apply_instant_effect(&mut self, effect: usize, (amplifier, scale): (i32, f64), source: &DamageSource, arena: &mut Arena) {
        let definition = &mob_effects()[effect];
        match definition.kind {
            EffectKind::Heal | EffectKind::Harm if heals(definition.kind, player_kind()) => {
                self.heal(instant_heal_amount(amplifier, scale));
            }
            EffectKind::Heal | EffectKind::Harm => {
                self.hurt(source, instant_harm_amount(amplifier, scale), arena);
            }
            _ => {
                self.apply_effect_tick(definition, amplifier, arena);
            }
        }
    }

    pub(super) fn max_health(&self) -> f32 {
        self.attributes.value(calcite_data::attribute_ids::MAX_HEALTH) as f32
    }

    pub(in crate::game) fn heal(&mut self, amount: f32) {
        let health = self.entity_data.health();
        if health > 0.0 {
            self.set_health(health + amount);
        }
    }
}
