use calcite_data::effect_ids::REGENERATION;
use calcite_loot::EntityParams;
use calcite_nbt::Tag;

use super::super::VillagerData;
use crate::game::play::EffectInstance;
use crate::world::containers::Trader;

const REGENERATION_TICKS: i32 = 200;
const OFFERS: &str = "Offers";
const XP: &str = "Xp";
const VILLAGER_DATA: &str = "VillagerData";
const ACTIVE_EFFECTS: &str = "active_effects";

pub fn career_regeneration() -> EffectInstance {
    EffectInstance::new(REGENERATION, REGENERATION_TICKS, 0, false, true)
}

pub fn trader_facts(trader: &Trader) -> EntityParams {
    let mut facts = trader.facts.clone();
    facts.this.effects = trader.effects.loot_facts();
    let Some(saved) = facts.this.saved.as_mut() else {
        return facts;
    };
    saved.insert(OFFERS.to_owned(), calcite_items::encode_offers(&trader.offers));
    match trader.effects.save() {
        Some(effects) => saved.insert(ACTIVE_EFFECTS.to_owned(), effects),
        None => saved.remove(ACTIVE_EFFECTS),
    };
    if trader.levels_up {
        saved.insert(XP.to_owned(), Tag::Int(trader.xp));
        if let Some(data) = saved.get(VILLAGER_DATA).and_then(VillagerData::load) {
            saved.insert(VILLAGER_DATA.to_owned(), VillagerData { level: trader.level, ..data }.save());
        }
    }
    facts
}
