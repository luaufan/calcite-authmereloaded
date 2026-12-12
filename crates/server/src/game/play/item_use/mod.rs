mod boat;
mod books;
pub(in crate::game::play) mod bundle;
mod instruments;
mod default_use;
mod kinetic;
mod bottle;
mod brush;
mod consume;
pub(in crate::game) use consume::{consume_volume_and_pitch, food_pitch};
mod cooldowns;
mod empty_map;
mod ender_eye;
mod equip;
pub(in crate::game) mod fishing;
pub(in crate::game) use fishing::Reel;
mod sounds;
mod steer;
mod teleport;
mod ammo;
mod riptide;
mod rockets;
mod archery;
mod crossbow;
mod trident;
mod throwing;
mod using;
mod water_placing;

use crate::outbox::Outbox;
use calcite_data::{ItemUseRule, UseDuration, bucket, item_interaction};
use calcite_items::{EquipmentSlot, ItemStack};


use super::advancements::Broadcast;
use super::buckets::Filled;
use super::chatting::Followup;
use super::combat::Arena;
use super::scores::Scores;
use super::sight::Signal;
use super::{PlayListener, SPECTATOR};
use crate::game::entities::{Entities, Entity, Hearing};
use crate::physics::Aabb;
use crate::game::{Shared, send};

pub(in crate::game) use ammo::{is_arrow, is_rocket};
pub(in crate::game) use crossbow::{charge_duration, charging_sounds, rotated, shot_pitch};
pub use cooldowns::{Cooldowns, cooldown_group};
pub use riptide::SpinStrike;
pub use using::{Using, uses_on_release};
pub use books::{ResolvedBook, UnresolvedBook};
pub use kinetic::{KineticEnemies, KineticTick};

use calcite_items::Value;

const LONG_USE: i32 = 72000;

#[derive(Default)]
pub struct ItemUse {
    using: Option<Using>,
    spin: riptide::Spin,
    cooldowns: Cooldowns,
    pickables: Vec<Aabb>,
    kinetic_tick: Option<kinetic::KineticTick>,
    stabbed: Option<kinetic::KineticEnemies>,
    lectern_book: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Swing {
    None,
    Predicted,
    Server,
}

pub enum Held {
    Hand,
    Same,
    To(ItemStack),
}

pub enum UseResult {
    Success { swing: Swing, held: Held },
    Fail,
    Pass,
}

impl UseResult {
    pub const CONSUME: UseResult = UseResult::Success {
        swing: Swing::None,
        held: Held::Hand,
    };
}

pub struct UseContext<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a mut Shared,
    pub scores: &'a mut Scores<'b>,
    pub announcements: &'a mut Vec<Broadcast>,
    pub hearing: Option<Hearing<'a>>,
    pub entities: Option<&'a mut Entities>,
}

pub struct UseOrigin<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a mut Shared,
    pub scores: &'a mut Scores<'b>,
    pub announcements: &'a mut Vec<Broadcast>,
    pub followups: &'a mut Vec<Followup>,
    pub steered: Option<&'a mut Entity>,
    pub pickables: &'a [Aabb],
    pub blockers: &'a [Aabb],
    pub dragon_breath: Option<i32>,
    pub book: Option<ResolvedBook>,
}

#[derive(Default)]
pub struct EntityRoom {
    pub pickables: Vec<Aabb>,
    pub blockers: Vec<Aabb>,
    pub dragon_breath: Option<i32>,
}

pub struct UseAround<'a, 'b> {
    pub steered: Option<&'a mut Entity>,
    pub room: &'b EntityRoom,
    pub book: Option<ResolvedBook>,
}

impl<'b> UseOrigin<'_, 'b> {
    pub fn context(&mut self) -> UseContext<'_, 'b> {
        UseContext {
            commands: self.commands,
            shared: self.shared,
            scores: self.scores,
            announcements: self.announcements,
            hearing: None,
            entities: None,
        }
    }
}

pub trait Stage<'b> {
    fn commands(&self) -> &Outbox;
    fn shared(&self) -> &Shared;
    fn hearing(&self) -> Option<Hearing<'_>>;
    fn entities(&self) -> Option<&Entities>;
    fn arena(&mut self) -> Arena<'_, 'b>;
    fn stop_riding(&mut self, player: &mut PlayListener);
}

impl<'b> Stage<'b> for UseContext<'_, 'b> {
    fn commands(&self) -> &Outbox {
        self.commands
    }

    fn shared(&self) -> &Shared {
        self.shared
    }

    fn hearing(&self) -> Option<Hearing<'_>> {
        self.hearing
    }

    fn entities(&self) -> Option<&Entities> {
        self.entities.as_deref()
    }

    fn arena(&mut self) -> Arena<'_, 'b> {
        Arena {
            commands: self.commands,
            shared: self.shared,
            scores: self.scores,
        }
    }

    fn stop_riding(&mut self, player: &mut PlayListener) {
        if let Some(store) = self.entities.as_deref_mut() {
            player.leave_vehicle_in_tick(store, self.shared, self.commands);
        }
    }
}

impl<'b> Stage<'b> for Arena<'_, 'b> {
    fn commands(&self) -> &Outbox {
        self.commands
    }

    fn shared(&self) -> &Shared {
        self.shared
    }

    fn hearing(&self) -> Option<Hearing<'_>> {
        None
    }

    fn entities(&self) -> Option<&Entities> {
        None
    }

    fn arena(&mut self) -> Arena<'_, 'b> {
        Arena {
            commands: self.commands,
            shared: self.shared,
            scores: self.scores,
        }
    }

    fn stop_riding(&mut self, player: &mut PlayListener) {
        player.leave_for_teleport(self.shared, self.commands);
    }
}

impl ItemUse {
    pub fn tick_cooldowns(&mut self) -> Vec<Vec<u8>> {
        self.cooldowns.tick()
    }

    pub fn is_on_cooldown(&self, stack: &ItemStack) -> bool {
        self.cooldowns.is_on_cooldown(stack)
    }
}

fn filled_use(filled: Filled, stack: &mut ItemStack) -> UseResult {
    let held = match filled {
        Filled::Pass => return UseResult::Pass,
        Filled::Fail => return UseResult::Fail,
        Filled::Kept(kept) => {
            *stack = kept;
            Held::Same
        }
        Filled::Transformed(filled) => {
            stack.count = 0;
            Held::To(filled)
        }
    };
    UseResult::Success {
        swing: Swing::Predicted,
        held,
    }
}

pub fn use_duration(stack: &ItemStack) -> i32 {
    match item_interaction(stack.item).use_duration {
        UseDuration::Fixed(ticks) => ticks,
        UseDuration::Instrument => stack.instrument().map_or(0, |instrument| instruments::instrument_ticks(instrument.use_duration)),
        UseDuration::Components => match stack.consumable() {
            Some(consumable) => consumable.consume_ticks(),
            None if stack.blocks_attacks() || stack.is_kinetic_weapon() => LONG_USE,
            None => 0,
        },
    }
}

impl PlayListener {
    pub fn is_item_on_cooldown(&self, stack: &ItemStack) -> bool {
        self.item_use.is_on_cooldown(stack)
    }

    pub(super) fn use_item_in_hand(&mut self, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        if self.game_mode == SPECTATOR {
            return UseResult::Pass;
        }
        let Some(mut stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
            return UseResult::Pass;
        };
        if self.item_use.is_on_cooldown(&stack) {
            return UseResult::Pass;
        }
        let old_count = stack.count;
        let hatches = item_interaction(stack.item).use_rule == ItemUseRule::SpawnEgg
            || calcite_data::bucket(stack.item).is_some_and(|bucket| matches!(bucket.kind, calcite_data::BucketKind::Mob { .. }));
        let old_damage = stack.damage_value();
        let result = self.use_stack(&mut stack, slot, origin);
        let context = &mut origin.context();
        let transformed = match &result {
            UseResult::Success { held: Held::To(to), .. } => Some(to.clone()),
            _ => None,
        };
        let unchanged = transformed.is_none()
            && stack.count == old_count
            && use_duration(&stack) <= 0
            && stack.damage_value() == old_damage;
        let held = transformed.as_ref().unwrap_or(&stack);
        let failed_use = matches!(result, UseResult::Fail) && use_duration(held) > 0 && !self.is_using_item();
        self.inventory.set_item_by_slot(slot, Some(stack).filter(|stack| !stack.is_empty()));
        if unchanged || failed_use {
            return result;
        }
        if let Some(to) = transformed {
            self.set_item_slot(slot, Some(to).filter(|stack| !stack.is_empty()), context);
        }
        if self.is_using_item() {
            return result;
        }
        if hatches {
            for packet in self.all_inventory_data(context.shared) {
                self.signal(Signal::Own(packet));
            }
        } else {
            self.send_all_inventory_data(context.commands, context.shared);
        }
        result
    }

    fn use_stack(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        let before = stack.clone();
        let instantly = use_duration(stack) <= 0;
        let result = match item_interaction(stack.item).use_rule {
            ItemUseRule::Bucket => self.use_bucket_stack(stack, origin),
            ItemUseRule::Bottle => self.fill_bottle(stack, origin),
            ItemUseRule::FoodOnAStick => self.steer_with(stack, slot, origin),
            ItemUseRule::Throw => self.throw_projectile(stack, origin),
            ItemUseRule::WindCharge => self.throw_wind_charge(stack, origin),
            ItemUseRule::Bow => self.draw_bow(stack, slot, origin),
            ItemUseRule::Crossbow => self.use_crossbow(stack, slot, origin),
            ItemUseRule::Trident => self.use_trident(stack, slot, origin),
            ItemUseRule::Fish => self.use_fishing_rod(stack, slot, origin),
            ItemUseRule::EmptyMap => self.use_empty_map(stack, origin),
            ItemUseRule::Rocket => self.boost_with_rocket(stack, origin),
            ItemUseRule::Boat => self.place_boat(stack, origin),
            ItemUseRule::PlaceOnWater => self.place_on_water(stack, slot, origin),
            ItemUseRule::WrittenBook => self.open_written_book(stack, slot, origin),
            ItemUseRule::WritableBook => self.open_writable_book(stack, origin),
            ItemUseRule::KnowledgeBook => self.read_knowledge_book(stack, origin),
            ItemUseRule::Spyglass => self.look_through_spyglass(stack, slot, origin),
            ItemUseRule::Instrument => self.play_instrument(stack, slot, origin),
            ItemUseRule::Bundle => self.open_bundle(stack, slot),
            ItemUseRule::SpawnEgg => self.hatch_in_fluid(stack, origin),
            ItemUseRule::EnderEye => self.throw_ender_eye(stack, slot, origin),
            _ => self.item_use(stack, slot, &mut origin.context()),
        };
        match result {
            UseResult::Success { swing, held } if instantly => UseResult::Success {
                swing,
                held: self.after_use(held, stack, &before, origin.commands),
            },
            result => result,
        }
    }

    pub(in crate::game::play) fn add_cooldown(&mut self, group: String, ticks: i32) -> Vec<u8> {
        self.item_use.cooldowns.add(group, ticks)
    }

    pub(in crate::game::play) fn after_use(&mut self, held: Held, stack: &ItemStack, before: &ItemStack, commands: &Outbox) -> Held {
        let mut held = match held {
            Held::Hand => Held::Same,
            held => held,
        };
        if let Some(remainder) = before.use_remainder() {
            let used = match &held {
                Held::To(to) => to,
                Held::Hand | Held::Same => stack,
            };
            if let Some(remainder) = self.convert_into_remainder(used, before.count, remainder, commands) {
                held = Held::To(remainder);
            }
        }
        if let Some(cooldown) = before.use_cooldown() {
            let packet = self.item_use.cooldowns.add(cooldown_group(before), cooldown.ticks());
            send(commands, packet);
        }
        held
    }

    pub(in crate::game::play) fn convert_into_remainder(&mut self, used: &ItemStack, count_before: i32, remainder: ItemStack, commands: &Outbox) -> Option<ItemStack> {
        if self.has_infinite_materials() || used.count >= count_before {
            return None;
        }
        if used.is_empty() {
            return Some(remainder);
        }
        self.handle_extra_items(remainder, commands);
        None
    }

    fn handle_extra_items(&mut self, mut extra: ItemStack, commands: &Outbox) {
        if !self.add_item(&mut extra) {
            self.drop_extra(extra, commands);
        }
    }

    pub(super) fn drop_extra(&mut self, extra: ItemStack, commands: &Outbox) {
        if let Some(drop) = self.prepare_drop(extra, false, true, commands) {
            self.signal(Signal::Thrown(drop));
        }
    }

    fn use_bucket_stack(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let Some(bucket) = bucket(stack.item) else {
            return UseResult::Pass;
        };
        let used = stack.clone();
        let filled = self.use_bucket(bucket, used, origin.commands, origin.shared, origin.scores, origin.followups);
        filled_use(filled, stack)
    }

    pub(super) fn set_item_slot(&mut self, slot: EquipmentSlot, stack: Option<ItemStack>, context: &mut UseContext) {
        let old = self.inventory.set_item_by_slot(slot, stack.clone());
        if let Some(sound) = self.equip_changed_sound(slot, old.as_ref(), stack.as_ref()) {
            send(context.commands, sound.packet.clone());
            self.signal(Signal::Announce(Broadcast::Sound(sound)));
        }
    }
}
