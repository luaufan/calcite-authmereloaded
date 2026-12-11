use crate::outbox::Outbox;
use calcite_items::{ItemCost, ItemStack, MerchantOffer, write_offers};
use calcite_nbt::Tag;
use calcite_protocol::play::{self, MerchantProgress, Sound};
use calcite_random::RandomSource;


use super::super::{Arena, PlayListener};
use super::super::advancements::Broadcast;
use super::super::chatting::Followup;
use super::super::scores::Scores;
use crate::game::Shared;
use super::layout::Kind;
use super::{Acting, present};
use crate::game::entities::mob::trading::{career_regeneration, roll_offers, should_level_up, trade_set_for, trader_facts, update_special_prices};
use crate::game::send;
use crate::game::sounds::PlacedSound;
use crate::world::containers::Trader;

const PAYMENT_A: usize = 0;
const PAYMENT_B: usize = 1;
const RESULT: usize = 2;
const INVENTORY_START: usize = 3;
const HOTBAR_START: usize = 30;
const INVENTORY_END: usize = 39;
const STILL_VALID_RANGE: f64 = 4.0;
const NOTIFY_DELAY: i32 = 20;
const BASE_POP_XP: i32 = 3;
const POP_XP_SPREAD: i32 = 4;
const LEVEL_UP_POP_XP: i32 = 5;
const BABY_PITCH: f32 = 1.5;
const ADULT_PITCH: f32 = 1.0;
const PITCH_SPREAD: f32 = 0.2;
const CUSTOM: &str = "minecraft:custom";
const TRADED: &str = "minecraft:traded_with_villager";

#[derive(Default)]
pub(super) struct MerchantState {
    active: Option<usize>,
    hint: i32,
}

fn recipe_for(offers: &[MerchantOffer], buy_a: Option<&ItemStack>, buy_b: Option<&ItemStack>, hint: i32) -> Option<usize> {
    if hint > 0 && (hint as usize) < offers.len() {
        let index = hint as usize;
        return offers[index].satisfied_by(buy_a, buy_b).then_some(index);
    }
    offers.iter().position(|offer| offer.satisfied_by(buy_a, buy_b))
}

fn shrink(stack: &mut Option<ItemStack>, count: i32) {
    if let Some(held) = stack.as_mut() {
        held.count -= count;
    }
    *stack = present(stack.take());
}

fn take(offer: &MerchantOffer, buy_a: &mut Option<ItemStack>, buy_b: &mut Option<ItemStack>) -> bool {
    if !offer.satisfied_by(buy_a.as_ref(), buy_b.as_ref()) {
        return false;
    }
    shrink(buy_a, offer.cost_a().count);
    if let Some(cost) = offer.cost_b() {
        shrink(buy_b, cost.count);
    }
    true
}

pub fn offers_packet(container: i32, trader: &Trader) -> Vec<u8> {
    let mut offers = Vec::new();
    write_offers(&trader.offers, &mut offers);
    let progress = MerchantProgress { level: trader.level, xp: trader.xp, show_progress: trader.levels_up, can_restock: trader.levels_up };
    play::merchant_offers(container, &offers, &progress)
}

impl PlayListener {
    pub fn open_merchant_menu(&mut self, villager: i32, title: &Tag, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.open_menu(Kind::Merchant(villager), title, &mut acting);
        let container = self.menus.active().id;
        if let Some(trader) = acting.world_level().trader(villager).filter(|trader| !trader.offers.is_empty()) {
            send(acting.commands, offers_packet(container, trader));
        }
        acting.finish(followups);
    }

    pub fn merchant_repriced(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let Some(id) = self.open_merchant_id() else {
            return;
        };
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.merchant_changed(&mut acting);
        let container = self.menus.active().id;
        if let Some(trader) = acting.world_level().trader(id) {
            send(acting.commands, offers_packet(container, trader));
        }
        acting.finish(followups);
    }

    pub fn award_custom_stat(&mut self, stat: &str, commands: &Outbox, scores: &mut Scores) {
        self.award_named_stat(CUSTOM, stat, 1, commands, scores);
    }

    pub fn hero_amplifier(&self) -> Option<i32> {
        self.effects.amplifier(calcite_data::effect_ids::HERO_OF_THE_VILLAGE)
    }

    pub fn open_merchant_id(&self) -> Option<i32> {
        match self.menus.open_kind() {
            Some(Kind::Merchant(id)) => Some(id),
            _ => None,
        }
    }

    fn merchant(&self) -> Option<i32> {
        match self.menus.active().kind {
            Kind::Merchant(id) => Some(id),
            _ => None,
        }
    }

    fn merchant_state(&mut self) -> &mut MerchantState {
        &mut self.menus.active_mut().contents.merchant
    }

    pub(super) fn merchant_still_valid(&self, acting_level: &crate::world::Level, eye: [f64; 3], id: i32) -> bool {
        acting_level
            .trader(id)
            .is_some_and(|trader| trader.trading == Some(self.entity_id()) && trader.alive && self.within_interaction_range(&trader.bounds, eye, STILL_VALID_RANGE))
    }

    pub(super) fn merchant_changed(&mut self, acting: &mut Acting) {
        let Some(id) = self.merchant() else {
            return;
        };
        self.merchant_state().active = None;
        let craft = &self.menus.active().contents.craft;
        let (buy_a, buy_b) = match &craft[PAYMENT_A] {
            None => (craft[PAYMENT_B].clone(), None),
            Some(first) => (Some(first.clone()), craft[PAYMENT_B].clone()),
        };
        if buy_a.is_none() {
            self.menus.active_mut().contents.result = None;
            return;
        }
        let hint = self.merchant_state().hint;
        let Some(trader) = acting.world_level().trader(id) else {
            return;
        };
        if !trader.offers.is_empty() {
            let offers = &trader.offers;
            let mut found = recipe_for(offers, buy_a.as_ref(), buy_b.as_ref(), hint);
            let mut active = None;
            if found.is_none_or(|index| offers[index].out_of_stock()) {
                active = found;
                found = recipe_for(offers, buy_b.as_ref(), buy_a.as_ref(), hint);
            }
            let result = match found.filter(|&index| !offers[index].out_of_stock()) {
                Some(index) => {
                    active = Some(index);
                    Some(offers[index].result.clone())
                }
                None => None,
            };
            self.merchant_state().active = active;
            self.menus.active_mut().contents.result = present(result);
        }
        let valid = self.menus.active().contents.result.is_some();
        self.notify_trade_updated(id, valid, acting);
    }

    fn notify_trade_updated(&mut self, id: i32, valid: bool, acting: &mut Acting) {
        let Some(trader) = acting.world_level_mut().trader_mut(id) else {
            return;
        };
        let interval = trader.voice.ambient_interval;
        if trader.ambient_sound_time <= -interval + NOTIFY_DELAY {
            return;
        }
        trader.ambient_sound_time = -interval;
        let sound = if valid { trader.voice.yes } else { trader.voice.no };
        self.trader_sound(id, sound, acting);
    }

    fn trader_sound(&mut self, id: i32, event: u32, acting: &mut Acting) {
        let Some(trader) = acting.world_level_mut().trader_mut(id) else {
            return;
        };
        let base = if trader.voice.baby { BABY_PITCH } else { ADULT_PITCH };
        let pitch = (trader.random.next_float() - trader.random.next_float()) * PITCH_SPREAD + base;
        if trader.voice.silent {
            return;
        }
        let (position, volume, source) = (trader.position, trader.voice.volume, trader.voice.source);
        let seed = acting.world_level().sound_seeds.borrow_mut().next_long();
        let sound = Sound { source, position, volume, pitch, seed };
        let packet = play::sound(event as i32, &sound);
        let placed = PlacedSound { range: None, level: self.level_index(), position, volume, packet };
        send(acting.commands, placed.packet.clone());
        acting.others.push(Broadcast::Sound(placed));
    }

    pub(super) fn merchant_may_pickup(&self, acting: &Acting) -> bool {
        let (Some(id), Some(index)) = (self.merchant(), self.menus.active().contents.merchant.active) else {
            return false;
        };
        let contents = &self.menus.active().contents;
        let (buy_a, buy_b) = (contents.craft[PAYMENT_A].as_ref(), contents.craft[PAYMENT_B].as_ref());
        let offer = acting.world_level().trader(id).and_then(|trader| trader.offers.get(index));
        offer.is_some_and(|offer| offer.satisfied_by(buy_a, buy_b) || offer.satisfied_by(buy_b, buy_a))
    }

    pub(super) fn take_trade(&mut self, taken: &ItemStack, acting: &mut Acting) {
        self.award_trade_crafted(taken, acting);
        let Some(id) = self.merchant() else {
            return;
        };
        let Some(index) = self.merchant_state().active else {
            return;
        };
        let Some(offer) = acting.world_level().trader(id).and_then(|trader| trader.offers.get(index)).cloned() else {
            return;
        };
        let contents = &mut self.menus.active_mut().contents;
        let (mut buy_a, mut buy_b) = (contents.craft[PAYMENT_A].clone(), contents.craft[PAYMENT_B].clone());
        if take(&offer, &mut buy_a, &mut buy_b) || take(&offer, &mut buy_b, &mut buy_a) {
            let contents = &mut self.menus.active_mut().contents;
            (contents.craft[PAYMENT_A], contents.craft[PAYMENT_B]) = (buy_a, buy_b);
            self.notify_trade(id, index, acting);
            self.award_named_stat(CUSTOM, TRADED, 1, acting.commands, acting.scores);
            self.merchant_changed(acting);
            self.merchant_changed(acting);
        }
    }

    fn award_trade_crafted(&mut self, taken: &ItemStack, acting: &mut Acting) {
        let count = std::mem::take(&mut self.menus.active_mut().contents.remove_count);
        self.award_crafted(taken, count, acting);
    }

    fn notify_trade(&mut self, id: i32, index: usize, acting: &mut Acting) {
        let Some(mut trader) = acting.world_level_mut().take_trader(id) else {
            return;
        };
        let offer = &mut trader.offers[index];
        offer.uses += 1;
        let (offer_xp, reward_exp, result) = (offer.xp, offer.reward_exp, offer.result.clone());
        trader.ambient_sound_time = -trader.voice.ambient_interval;
        if !trader.levels_up {
            if reward_exp {
                let pop_xp = BASE_POP_XP + trader.random.next_int_bounded(POP_XP_SPREAD);
                trader.done.orbs.push(pop_xp);
            }
            let merchant = trader_facts(&trader).this;
            acting.world_level_mut().lend_trader(id, trader);
            let mut arena = Arena { commands: acting.commands, shared: acting.shared, scores: acting.scores };
            self.trigger_villager_trade(&result, merchant, &mut arena);
            return;
        }
        let mut pop_xp = BASE_POP_XP + trader.random.next_int_bounded(POP_XP_SPREAD);
        trader.xp = trader.xp.wrapping_add(offer_xp);
        trader.done.last_traded = true;
        let mut repriced = false;
        if should_level_up(trader.level, trader.xp) {
            repriced = self.increase_merchant_career(&mut trader, acting);
            if trader.regenerates {
                trader.effects.add(career_regeneration());
            }
            pop_xp += LEVEL_UP_POP_XP;
        }
        if reward_exp {
            trader.done.orbs.push(pop_xp);
        }
        let villager = trader_facts(&trader).this;
        let offered = !trader.offers.is_empty();
        acting.world_level_mut().lend_trader(id, trader);
        if repriced && offered {
            self.merchant_changed(acting);
            if let Some(trader) = acting.world_level().trader(id) {
                send(acting.commands, offers_packet(self.menus.active().id, trader));
            }
        }
        let mut arena = Arena { commands: acting.commands, shared: acting.shared, scores: acting.scores };
        self.trigger_villager_trade(&result, villager, &mut arena);
    }

    fn increase_merchant_career(&mut self, trader: &mut Trader, acting: &mut Acting) -> bool {
        trader.level += 1;
        trader.done.levels_gained += 1;
        let Some(set) = trade_set_for(trader.profession, trader.level) else {
            return false;
        };
        let level = self.level_index();
        let made = roll_offers(&set, &trader_facts(trader), trader.position, &mut acting.shared.world, level);
        trader.offers.extend(made);
        update_special_prices(&mut trader.offers, trader.reputation, trader.hero);
        true
    }

    pub(super) fn quick_move_merchant(&mut self, index: usize, acting: &mut Acting) -> Option<ItemStack> {
        let clicked = self.menu_item(acting, index)?.clone();
        let mut stack = clicked.clone();
        let moved = match index {
            RESULT => self.move_item_stack_to(&mut stack, INVENTORY_START, INVENTORY_END, true, acting),
            PAYMENT_A | PAYMENT_B => self.move_item_stack_to(&mut stack, INVENTORY_START, INVENTORY_END, false, acting),
            INVENTORY_START..HOTBAR_START => self.move_item_stack_to(&mut stack, HOTBAR_START, INVENTORY_END, false, acting),
            _ => self.move_item_stack_to(&mut stack, INVENTORY_START, HOTBAR_START, false, acting),
        };
        if !moved {
            return None;
        }
        if index == RESULT {
            let count = clicked.count - stack.count;
            if count > 0 {
                self.menus.active_mut().contents.remove_count += count;
                self.award_trade_crafted(&clicked, acting);
            }
        }
        if stack.is_empty() {
            self.set_by_player_from(index, None, Some(&clicked), acting);
        } else {
            self.put_menu_item(index, Some(stack.clone()), acting);
            self.slot_changed(index, acting);
        }
        if stack.count == clicked.count {
            return None;
        }
        self.on_take(index, &mut stack, acting);
        Some(clicked)
    }

    pub(super) fn select_trade(&mut self, index: i32, acting: &mut Acting) {
        if self.merchant().is_none() || !self.menu_still_valid(acting.shared) {
            return;
        }
        self.merchant_state().hint = index;
        self.merchant_changed(acting);
        self.try_move_items(index, acting);
    }

    fn try_move_items(&mut self, index: i32, acting: &mut Acting) {
        let Some(id) = self.merchant() else {
            return;
        };
        let Some(offer) = usize::try_from(index).ok().and_then(|index| acting.world_level().trader(id)?.offers.get(index).cloned()) else {
            return;
        };
        for payment in [PAYMENT_A, PAYMENT_B] {
            let Some(mut old) = self.menus.active().contents.craft[payment].clone() else {
                continue;
            };
            if !self.move_item_stack_to(&mut old, INVENTORY_START, INVENTORY_END, true, acting) {
                return;
            }
            self.menus.active_mut().contents.craft[payment] = present(Some(old));
            self.merchant_changed(acting);
        }
        let craft = &self.menus.active().contents.craft;
        if craft[PAYMENT_A].is_some() || craft[PAYMENT_B].is_some() {
            return;
        }
        self.move_to_payment(PAYMENT_A, &offer.cost_a, acting);
        if let Some(cost) = &offer.cost_b {
            self.move_to_payment(PAYMENT_B, cost, acting);
        }
    }

    fn move_to_payment(&mut self, payment: usize, cost: &ItemCost, acting: &mut Acting) {
        for slot in INVENTORY_START..INVENTORY_END {
            let Some(held) = self.menu_item(acting, slot).filter(|held| cost.test(held)).cloned() else {
                continue;
            };
            let current = self.menus.active().contents.craft[payment].clone();
            if current.as_ref().is_some_and(|current| !current.same_item_same_components(&held)) {
                continue;
            }
            let max = held.max_stack_size();
            let current_count = current.as_ref().map_or(0, |current| current.count);
            let moving = (max - current_count).min(held.count);
            let payment_stack = held.copy_with_count(current_count + moving);
            self.put_menu_item(slot, Some(held.copy_with_count(held.count - moving)), acting);
            let full = payment_stack.count >= max;
            self.menus.active_mut().contents.craft[payment] = present(Some(payment_stack));
            self.merchant_changed(acting);
            if full {
                break;
            }
        }
    }
}
