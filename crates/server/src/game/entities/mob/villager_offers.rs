use calcite_loot::LootParams;

use calcite_data::entity_data_ids::VILLAGER_DATA_VILLAGER_DATA;

use super::trading::{offers_from_set, trade_set_for};
use super::view::MobCtx;
use super::VillagerData;
use crate::game::entities::Entity;
use crate::game::entities::tick::Effect;
use crate::world::explorer_maps::Peeking;

pub fn awaits_trades(entity: &Entity) -> bool {
    let Some(villager) = super::villager_of(entity) else {
        return false;
    };
    let data = VillagerData::of(&entity.data, VILLAGER_DATA_VILLAGER_DATA);
    villager.offers.is_none() && (trade_set_for(data.profession, data.level).is_some() || super::may_take_job(entity))
}

impl MobCtx<'_> {
    pub(super) fn ensure_offers(&mut self) {
        if self.villager.as_ref().is_none_or(|villager| villager.offers.is_some()) {
            return;
        }
        let data = self.villager_data();
        let Some(set) = trade_set_for(data.profession, data.level) else {
            if let Some(villager) = self.villager.as_deref_mut() {
                villager.offers = Some(Vec::new());
            }
            return;
        };
        let Some(facts) = self.villager.as_deref_mut().and_then(|villager| villager.trade_facts.take()) else {
            self.effects.push(Effect::EnsureOffers);
            return;
        };
        let world = self.me.world;
        let peeking = Peeking::new(&world.levels[self.me.level]);
        let loot = LootParams {
            state: None,
            origin: self.me.body.position,
            tool: None,
            breaker: false,
            block_entity: None,
            explosion_radius: None,
            entity: Some(&facts),
            level: &peeking,
            dynamic: &[],
            container: None,
            additional_cost: true,
            enchantment: None,
        };
        let saved_sequences = world.random_sequences.lock().clone();
        let saved_random = self.level_random.clone();
        let made = match &set.random_sequence {
            Some(sequence) => offers_from_set(&set, &loot, &mut world.random_sequences.lock().get(sequence, world.seed)),
            None => offers_from_set(&set, &loot, self.level_random),
        };
        if peeking.explored() {
            *world.random_sequences.lock() = saved_sequences;
            *self.level_random = saved_random;
            self.effects.push(Effect::EnsureOffers);
            return;
        }
        if let Some(villager) = self.villager.as_deref_mut() {
            villager.offers = Some(made);
            villager.trade_facts = Some(facts);
        }
    }
}
