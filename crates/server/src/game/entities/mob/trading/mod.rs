mod catalog;
mod facts;

use calcite_items::{ItemCost, ItemStack, MerchantOffer, Patch, Value};
use calcite_loot::{EntityParams, IntProvider, LootFloat, LootParams, LootRandom, computed_float, computed_int, conditions_hold, modified_item};

use crate::world::World;
use crate::world::explorer_maps::Exploring;

pub use facts::{career_regeneration, trader_facts};
pub use catalog::{Catalog, TradeSet, build as build_catalog, catalog, install as install_catalog};
use catalog::{TradeCost, VillagerTrade};

const VILLAGER_TRADES: &str = "minecraft:villager_trade";
const ENCHANTMENTS: &str = "minecraft:enchantment";
const ADDITIONAL_TRADE_COST: &str = "minecraft:additional_trade_cost";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
const LEVEL_XP: [i32; 5] = [0, 10, 70, 150, 250];
const MAX_LEVEL: i32 = 5;
const HERO_BASE: f32 = 0.3;
const HERO_PER_LEVEL: f32 = 0.0625;

fn int(provider: &IntProvider, params: &LootParams<'_>, random: &mut impl LootRandom) -> i32 {
    crate::uncaught::uncaught(computed_int(provider, params, random)).unwrap_or_else(|message| {
        crate::log::error(&format!("A villager trade number failed: {message}"));
        0
    })
}

fn float(provider: &LootFloat, params: &LootParams<'_>, random: &mut impl LootRandom) -> f32 {
    crate::uncaught::uncaught(computed_float(provider, params, random)).unwrap_or_else(|message| {
        crate::log::error(&format!("A villager trade number failed: {message}"));
        0.0
    })
}

fn item_cost(cost: &TradeCost, params: &LootParams<'_>, random: &mut impl LootRandom, additional: i32) -> ItemCost {
    let max = ItemStack::new(cost.item, 1, Patch::default()).max_stack_size();
    let count = int(&cost.count, params, random).wrapping_add(additional).clamp(0, max);
    ItemCost { item: cost.item, count, components: cost.components.clone() }
}

fn stored_enchantments(stack: &ItemStack) -> Vec<u32> {
    match stack.component(STORED_ENCHANTMENTS) {
        Some(Value::Map(entries)) => entries.iter().filter_map(|(id, _)| if let Value::Reference(id) = id { Some(*id) } else { None }).collect(),
        _ => Vec::new(),
    }
}

fn offer(trade: &VillagerTrade, params: &LootParams<'_>, random: &mut impl LootRandom) -> Option<MerchantOffer> {
    if let Some(predicate) = &trade.merchant_predicate
        && !crate::uncaught::uncaught(conditions_hold(std::slice::from_ref(predicate), params, random))
    {
        return None;
    }
    let mut result = trade.gives.clone();
    let mut additional = 0;
    if let Some(modifier) = &trade.given_item_modifier {
        result = crate::uncaught::uncaught(modified_item(modifier, result, params, random));
        if result.is_empty() {
            return None;
        }
    }
    if let Some(Value::Int(cost)) = result.component(ADDITIONAL_TRADE_COST).cloned() {
        result.remove_component(ADDITIONAL_TRADE_COST);
        additional += cost;
    }
    if let Some(doubled) = &trade.double_trade_price_enchantments {
        let doubled = doubled.members(ENCHANTMENTS);
        if stored_enchantments(&result).iter().any(|enchantment| doubled.contains(enchantment)) {
            additional *= 2;
        }
    }
    let cost_a = item_cost(&trade.wants, params, random, additional);
    if cost_a.count < 1 {
        return None;
    }
    let cost_b = trade.additional_wants.as_ref().map(|cost| item_cost(cost, params, random, 0));
    if cost_b.as_ref().is_some_and(|cost| cost.count < 1) {
        return None;
    }
    let max_uses = int(&trade.max_uses, params, random).max(1);
    let xp = int(&trade.xp, params, random).max(0);
    let discount = float(&trade.reputation_discount, params, random).max(0.0);
    Some(MerchantOffer::new(cost_a, cost_b, result, max_uses, xp, discount))
}

pub fn offers_from_set(set: &TradeSet, params: &LootParams<'_>, random: &mut impl LootRandom) -> Vec<MerchantOffer> {
    let catalog = catalog();
    let trades = &catalog.trades;
    let wanted = int(&set.amount, params, random);
    let mut candidates = set.trades.members(VILLAGER_TRADES);
    let mut found = Vec::new();
    while (found.len() as i32) < wanted && !candidates.is_empty() {
        let roll = random.next_int_bounded(candidates.len() as i32) as usize;
        let candidate = if set.allow_duplicates { candidates[roll] } else { candidates.remove(roll) };
        let made = trades.get(candidate as usize).and_then(|trade| offer(trade, params, random));
        match made {
            Some(made) => found.push(made),
            None if set.allow_duplicates => {
                candidates.remove(roll);
            }
            None => {}
        }
    }
    found
}

pub fn roll_offers(set: &TradeSet, facts: &EntityParams, origin: [f64; 3], world: &mut World, level: usize) -> Vec<MerchantOffer> {
    let sequences = world.random_sequences.clone();
    let world_seed = world.seed;
    let world_level = &mut world.levels[level];
    let mut random = world_level.random.clone();
    let made = {
        let exploring = Exploring::new(world_level);
        let loot = LootParams {
            state: None,
            origin,
            tool: None,
            breaker: false,
            block_entity: None,
            explosion_radius: None,
            entity: Some(facts),
            level: &exploring,
            dynamic: &[],
            container: None,
            additional_cost: true,
            enchantment: None,
        };
        match &set.random_sequence {
            Some(sequence) => offers_from_set(set, &loot, &mut sequences.lock().get(sequence, world_seed)),
            None => offers_from_set(set, &loot, &mut random),
        }
    };
    if set.random_sequence.is_none() {
        world_level.random = random;
    }
    made
}

pub fn trade_set_for(profession: i32, level: i32) -> Option<std::sync::Arc<TradeSet>> {
    let name = calcite_data::professions().get(profession as usize)?.trade_sets.get(usize::try_from(level - 1).ok()?).copied().flatten()?;
    catalog().set(name)
}

pub fn should_level_up(level: i32, xp: i32) -> bool {
    (1..MAX_LEVEL).contains(&level) && xp >= LEVEL_XP[level as usize]
}

pub fn hero_modifier(amplifier: Option<i32>) -> f64 {
    amplifier.map_or(0.0, |amplifier| f64::from(HERO_BASE + HERO_PER_LEVEL * amplifier as f32))
}

pub fn update_special_prices(offers: &mut [MerchantOffer], reputation: i32, hero: f64) {
    for offer in offers.iter_mut() {
        offer.special_price = 0;
    }
    for offer in offers.iter_mut() {
        if reputation != 0 {
            offer.special_price = offer.special_price.wrapping_sub((reputation as f32 * offer.price_multiplier).floor() as i32);
        }
        if hero > 0.0 {
            let reduction = (hero * f64::from(offer.cost_a.count)).floor() as i32;
            offer.special_price = offer.special_price.wrapping_sub(reduction.max(1));
        }
    }
}
