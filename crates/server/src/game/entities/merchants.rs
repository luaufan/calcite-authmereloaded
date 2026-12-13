use calcite_data::entity_data_ids::VILLAGER_DATA_VILLAGER_DATA;
use calcite_loot::EntityParams;

use super::mob::trading::{catalog, roll_offers, trade_set_for};
use super::mob::wandering_trader::{TRADE_SETS, trader_of, trader_of_mut};
use super::mob::{self, VillagerData};
use crate::game::Game;

impl Game {
    pub(in crate::game) fn ensure_villager_offers(&mut self, level: usize, id: i32) {
        let Some(villager) = self.entities[level].get_mut(id).and_then(mob::villager_of_mut) else {
            return;
        };
        if villager.offers.is_some() {
            return;
        }
        villager.offers = Some(Vec::new());
        self.update_trades(level, id);
    }

    pub(in crate::game) fn ensure_wanderer_offers(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        if trader_of(entity).is_none_or(|trader| trader.offers.is_some()) {
            return;
        }
        let origin = entity.body.position;
        let facts = self.villager_trade_facts(level, id);
        let mut made = Vec::new();
        for name in TRADE_SETS {
            if let (Some(set), Some(facts)) = (catalog().set(name), facts.as_ref()) {
                made.extend(roll_offers(&set, facts, origin, &mut self.shared.world, level));
            }
        }
        if let Some(trader) = self.entities[level].get_mut(id).and_then(trader_of_mut) {
            trader.offers = Some(made);
        }
    }

    pub(in crate::game) fn villager_trade_facts(&self, level: usize, id: i32) -> Option<EntityParams> {
        let entity = self.entities[level].get(id)?;
        let mut this = mob::loot_facts(entity, &self.shared.world.levels[level]);
        self.complete_own_facts(level, id, &mut this);
        Some(EntityParams { this, ..EntityParams::default() })
    }

    pub(in crate::game) fn update_trades(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let data = VillagerData::of(&entity.data, VILLAGER_DATA_VILLAGER_DATA);
        let Some(set) = trade_set_for(data.profession, data.level) else {
            return;
        };
        let origin = entity.body.position;
        let Some(facts) = self.villager_trade_facts(level, id) else {
            return;
        };
        let made = roll_offers(&set, &facts, origin, &mut self.shared.world, level);
        if let Some(villager) = self.entities[level].get_mut(id).and_then(mob::villager_of_mut) {
            villager.offers.get_or_insert_with(Vec::new).extend(made);
        }
    }
}
