use calcite_advancements::{Key, Trigger};
use calcite_loot::{EntityParams, LootCondition, LootParams, conditions_hold};

use super::{PlayerAdvancements, Rewards};

fn player_holds(condition: &LootCondition, player: &EntityParams, rewards: &Rewards) -> bool {
    let params = LootParams {
        state: None,
        origin: rewards.position,
        tool: None,
        breaker: false,
        block_entity: None,
        explosion_radius: None,
        entity: Some(player),
        level: rewards.here,
        dynamic: &[],
        container: None,
        additional_cost: false,
        enchantment: None,
    };
    crate::uncaught::uncaught(rewards.here.random.draw_shared(|random| conditions_hold(std::slice::from_ref(condition), &params, random)))
}

impl PlayerAdvancements {
    pub fn has_player_conditions(&self) -> bool {
        self.set.has_player_conditions()
    }

    pub fn listens_to_location(&self) -> bool {
        !self.registered.location.is_empty()
    }

    pub(super) fn player_matches(&self, key: Key, rewards: &Rewards) -> bool {
        match (self.set.player(key), rewards.player.as_ref()) {
            (Some(condition), Some(player)) => player_holds(condition, player, rewards),
            _ => true,
        }
    }

    pub fn location(&mut self, player: &EntityParams, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.location, rewards, |trigger| {
            matches!(trigger, Trigger::Location(condition) if condition.as_ref().is_none_or(|condition| player_holds(condition, player, rewards)))
        });
        self.award_all(matched, rewards);
    }
}
