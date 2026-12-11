use calcite_advancements::{KillCriterion, Trigger};
use calcite_loot::{EntityFacts, EntityParams, LootCondition, LootParams, Place, conditions_hold, damage_source_matches};

use super::{PlayerAdvancements, Rewards};
use crate::world::Level;

#[derive(Clone, Default)]
pub struct KillingBlow {
    pub kind: u32,
    pub source: Option<EntityFacts>,
    pub direct: Option<EntityFacts>,
}

pub struct Killing<'a> {
    pub entity: EntityFacts,
    pub blow: &'a KillingBlow,
    pub origin: [f64; 3],
    pub level: &'a Level,
}

fn kill_matches(criterion: &KillCriterion, killing: &Killing) -> bool {
    let blow = (killing.blow.kind, killing.blow.source.as_ref(), killing.blow.direct.as_ref());
    if criterion.killing_blow.as_ref().is_some_and(|predicate| !damage_source_matches(predicate, blow, &Place { origin: killing.origin, level: killing.level })) {
        return false;
    }
    entity_conditions_hold(&criterion.entity, (&killing.entity, killing.origin, killing.level))
}

pub(super) fn entity_conditions_hold(conditions: &[LootCondition], (entity, origin, level): (&EntityFacts, [f64; 3], &Level)) -> bool {
    let entity = EntityParams { this: entity.clone(), ..EntityParams::default() };
    let params = LootParams {
        state: None,
        origin,
        tool: None,
        breaker: false,
        block_entity: None,
        explosion_radius: None,
        entity: Some(&entity),
        level,
        dynamic: &[],
        container: None,
        additional_cost: false,
        enchantment: None,
    };
    crate::uncaught::uncaught(level.random.draw_shared(|random| conditions_hold(conditions, &params, random)))
}

impl PlayerAdvancements {
    pub fn killed_entity(&mut self, killing: &Killing, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.killed_entity, rewards, |trigger| matches!(trigger, Trigger::KilledEntity(criterion) if kill_matches(criterion, killing)));
        self.award_all(matched, rewards);
    }

    pub fn killed_by_entity(&mut self, killing: &Killing, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.killed_by_entity, rewards, |trigger| matches!(trigger, Trigger::KilledByEntity(criterion) if kill_matches(criterion, killing)));
        self.award_all(matched, rewards);
    }

    pub fn kill_mob_near_sculk_catalyst(&mut self, killing: &Killing, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.kill_mob_near_sculk_catalyst, rewards, |trigger| matches!(trigger, Trigger::KillMobNearSculkCatalyst(criterion) if kill_matches(criterion, killing)));
        self.award_all(matched, rewards);
    }
}
