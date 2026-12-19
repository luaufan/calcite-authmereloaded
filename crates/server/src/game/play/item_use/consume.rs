use calcite_items::{ConsumeEffect, ConsumeListener, Consumable, EffectSet, EquipmentSlot, ItemStack, registry_tag};
use calcite_random::RandomSource;

use calcite_data::damage_type_ids::INDIRECT_MAGIC;
use calcite_data::effect_ids::BAD_OMEN;
use calcite_data::{mob_effects, potion_effects};

use super::super::combat::DamageSource;
use super::super::effects::EffectInstance;
use super::super::PlayListener;
use super::super::block_item::Used;
use super::sounds::registered;
use super::super::scores::Scores;
use super::super::sight::Signal;
use super::{Held, Stage, Swing, UseContext, UseResult};
use crate::game::Shared;
use crate::outbox::Outbox;
use crate::game::sounds::PLAYERS;

const MOB_EFFECTS: &str = "minecraft:mob_effect";
const EAT: &str = "minecraft:eat";
const DRINK: &str = "minecraft:drink";
const BURP: &str = "minecraft:entity.player.burp";
const FINISH_PARTICLES: i32 = 16;
pub const TICK_PARTICLES: i32 = 5;
const QUIET_EAT: f32 = 0.5;
const EAT_PITCH_SPREAD: f32 = 0.2;
const DRINK_VOLUME: f32 = 0.5;
const DRINK_PITCH_MIN: f32 = 0.9;
const FOOD_PITCH_SPREAD: f32 = 0.4;
const BURP_VOLUME: f32 = 0.5;
const PARTICLE_DRAWS: i32 = 4;
const OMEN_DURATION: i32 = 120000;

pub(in crate::game) fn consume_volume_and_pitch(drinks: bool, random: &mut impl RandomSource) -> (f32, f32) {
    if drinks {
        (DRINK_VOLUME, random.next_float() * (1.0 - DRINK_PITCH_MIN) + DRINK_PITCH_MIN)
    } else {
        (if random.next_boolean() { QUIET_EAT } else { 1.0 }, random.triangle_f32(1.0, EAT_PITCH_SPREAD))
    }
}

pub(in crate::game) fn food_pitch(random: &mut impl RandomSource) -> f32 {
    random.triangle_f32(1.0, FOOD_PITCH_SPREAD)
}

impl PlayListener {
    pub(super) fn start_consuming(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, context: &mut UseContext) -> UseResult {
        let Some(consumable) = stack.consumable() else {
            return UseResult::Pass;
        };
        if !self.can_consume(stack) {
            return UseResult::Fail;
        }
        if consumable.consume_ticks() > 0 {
            self.start_using_item(slot, stack);
            return UseResult::CONSUME;
        }
        self.on_consume(stack, context);
        UseResult::Success {
            swing: Swing::None,
            held: Held::Same,
        }
    }

    pub(in crate::game::play) fn consume_instead_of_placing(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, (commands, shared, scores): (&Outbox, &mut Shared, &mut Scores)) -> Used {
        let Some(consumable) = stack.consumable() else {
            return Used::Pass;
        };
        if !self.can_consume(stack) {
            return Used::Fail;
        }
        if consumable.consume_ticks() > 0 {
            self.start_using_item(slot, stack);
            return Used::Consume;
        }
        let mut announcements = Vec::new();
        let mut context = UseContext { commands, shared, scores, announcements: &mut announcements, hearing: None, entities: None };
        self.on_consume(stack, &mut context);
        for announcement in announcements {
            self.signal(Signal::Announce(announcement));
        }
        Used::Consume
    }

    fn can_consume(&self, stack: &ItemStack) -> bool {
        stack
            .food()
            .is_none_or(|food| self.abilities.invulnerable() || food.can_always_eat || self.food.needs_food())
    }

    pub(super) fn on_consume(&mut self, stack: &mut ItemStack, context: &mut UseContext) {
        let used = stack.clone();
        let Some(consumable) = used.consumable() else {
            return;
        };
        self.emit_consume_effects(&consumable, &used, FINISH_PARTICLES, context);
        self.award_item_used(used.item, context.commands, context.scores);
        let (advancements, mut rewards) = self.rewards(context.commands, context.shared, context.scores.board, context.announcements);
        advancements.consume_item(&used, &mut rewards);
        self.apply_consume_listeners(&used, &consumable, context);
        for effect in consumable.consume_effects() {
            self.apply_consume_effect(effect, context);
        }
        self.vibrate(if consumable.drinks() { DRINK } else { EAT });
        stack.consume(1, self.has_infinite_materials());
    }

    fn apply_consume_listeners(&mut self, used: &ItemStack, consumable: &Consumable, context: &mut UseContext) {
        for listener in used.consume_listeners() {
            match listener {
                ConsumeListener::Food => self.eat_food(used, consumable, context),
                ConsumeListener::Potion => self.drink_potion(used, context),
                ConsumeListener::Stew => self.eat_stew(used, context),
                ConsumeListener::OminousBottle => self.drink_ominous_bottle(used, context),
            }
        }
    }

    fn eat_food(&mut self, used: &ItemStack, consumable: &Consumable, context: &mut UseContext) {
        let Some(food) = used.food() else {
            return;
        };
        if let Some(sound) = consumable.sound {
            let pitch = food_pitch(&mut self.random);
            self.sound_for_others(sound, PLAYERS, 1.0, pitch, context);
        }
        self.food.add(food.nutrition, food.saturation);
        let pitch = self.random.next_float() * (1.0 - DRINK_PITCH_MIN) + DRINK_PITCH_MIN;
        self.sound_for_others(registered(BURP), PLAYERS, BURP_VOLUME, pitch, context);
    }

    fn drink_potion(&mut self, used: &ItemStack, context: &mut UseContext) {
        let Some(contents) = used.potion_contents() else {
            return;
        };
        let scale = used.potion_duration_scale();
        let base = contents.potion.map_or(&[][..], potion_effects).iter().map(EffectInstance::from_potion);
        let custom = contents.custom_effects.iter().map(EffectInstance::from_value);
        for instance in base.chain(custom) {
            self.apply_potion_effect(instance.with_scaled_duration(scale), context);
        }
    }

    fn eat_stew(&mut self, used: &ItemStack, context: &mut UseContext) {
        for entry in used.suspicious_stew_effects().unwrap_or_default() {
            self.add_effect(EffectInstance::new(entry.effect as usize, entry.duration, 0, false, true), &mut context.arena());
        }
    }

    fn drink_ominous_bottle(&mut self, used: &ItemStack, context: &mut UseContext) {
        let Some(amplifier) = used.ominous_bottle_amplifier() else {
            return;
        };
        let mut omen = EffectInstance::new(BAD_OMEN, OMEN_DURATION, amplifier, false, false);
        omen.show_icon = true;
        self.add_effect(omen, &mut context.arena());
    }

    fn apply_potion_effect(&mut self, instance: EffectInstance, context: &mut UseContext) {
        if !mob_effects()[instance.effect].instantaneous {
            self.add_effect(instance, &mut context.arena());
            return;
        }
        let culprit = self.culprit(context.scores.board);
        let source = DamageSource {
            kind: INDIRECT_MAGIC.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        self.apply_instant_effect(instance.effect, (instance.amplifier, 1.0), &source, &mut context.arena());
    }

    pub(super) fn emit_consume_effects(&mut self, consumable: &Consumable, stack: &ItemStack, particles: i32, context: &mut UseContext) {
        if consumable.has_consume_particles && !stack.is_empty() {
            for _ in 0..particles * PARTICLE_DRAWS {
                self.random.next_float();
            }
        }
        if let Some(sound) = consumable.sound {
            let (volume, pitch) = consume_volume_and_pitch(consumable.drinks(), &mut self.random);
            self.sound_for_others(sound, PLAYERS, volume, pitch, context);
        }
    }

    pub(in crate::game::play) fn apply_consume_effect<'b>(&mut self, effect: ConsumeEffect, context: &mut impl Stage<'b>) {
        match effect {
            ConsumeEffect::ApplyEffects { effects, probability } => {
                if self.random.next_float() >= probability {
                    return;
                }
                for effect in effects {
                    self.add_effect(EffectInstance::from_value(effect).without_hidden(), &mut context.arena());
                }
            }
            ConsumeEffect::RemoveEffects(set) => {
                let effects = match set {
                    EffectSet::Tag(tag) => registry_tag(MOB_EFFECTS, tag).unwrap_or_default(),
                    EffectSet::Direct(effects) => effects,
                };
                for effect in effects {
                    self.remove_effect(effect as usize, &mut context.arena());
                }
            }
            ConsumeEffect::ClearAllEffects => {
                self.remove_all_effects(&mut context.arena());
            }
            ConsumeEffect::PlaySound(sound) => self.sound_at_block(sound, PLAYERS, (1.0, 1.0), context),
            ConsumeEffect::TeleportRandomly { diameter, directional } => self.teleport_randomly(diameter, directional, context),
        }
    }
}
