use calcite_advancements::Trigger;
use calcite_loot::EntityFacts;

use super::kills::entity_conditions_hold;
use super::listeners::item_match;
use super::{PlayerAdvancements, Rewards};
use crate::world::Level;

pub struct Interaction<'a> {
    pub entity: EntityFacts,
    pub origin: [f64; 3],
    pub level: &'a Level,
}

impl PlayerAdvancements {
    pub fn interacted_with_entity(&mut self, used: &calcite_items::ItemStack, interaction: &Interaction, rewards: &mut Rewards) {
        let place = (&interaction.entity, interaction.origin, interaction.level);
        let matched = self.registered_matching(&self.set.listeners.interacted_with_entity, rewards, |trigger| {
            matches!(trigger, Trigger::InteractedWithEntity { item, entity } if item_match(item, used) && entity_conditions_hold(entity, place))
        });
        self.award_all(matched, rewards);
    }
}

impl PlayerAdvancements {
    pub fn thrown_item_picked_up_by_entity(&mut self, picked: &calcite_items::ItemStack, interaction: &Interaction, rewards: &mut Rewards) {
        let place = (&interaction.entity, interaction.origin, interaction.level);
        let matched = self.registered_matching(&self.set.listeners.thrown_item_picked_up_by_entity, rewards, |trigger| {
            matches!(trigger, Trigger::ThrownItemPickedUpByEntity { item, entity } if item_match(item, picked) && entity_conditions_hold(entity, place))
        });
        self.award_all(matched, rewards);
    }

    pub fn thrown_item_picked_up_by_player(&mut self, stack: &calcite_items::ItemStack, thrower: &EntityFacts, (origin, level): ([f64; 3], &Level), rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.thrown_item_picked_up_by_player, rewards, |trigger| {
            matches!(trigger, Trigger::ThrownItemPickedUpByPlayer { item, entity }
                if item_match(item, stack) && entity_conditions_hold(entity, (thrower, origin, level)))
        });
        self.award_all(matched, rewards);
    }

    pub fn sheared_equipment(&mut self, stack: &calcite_items::ItemStack, wearer: &EntityFacts, (origin, level): ([f64; 3], &Level), rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.sheared_equipment, rewards, |trigger| {
            matches!(trigger, Trigger::ShearedEquipment { item, entity }
                if item_match(item, stack) && entity_conditions_hold(entity, (wearer, origin, level)))
        });
        self.award_all(matched, rewards);
    }

    pub fn killed_by_arrow(&mut self, victims: &[EntityFacts], weapon: Option<&calcite_items::ItemStack>, (origin, level): ([f64; 3], &Level), rewards: &mut Rewards) {
        let mut kinds: Vec<u32> = victims.iter().map(|victim| victim.kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let matched = self.registered_matching(&self.set.listeners.killed_by_arrow, rewards, |trigger| {
            let Trigger::KilledByArrow { victims: wanted, unique_entity_types, fired_from_weapon } = trigger else {
                return false;
            };
            if !fired_from_weapon.as_ref().is_none_or(|test| weapon.is_some_and(|weapon| calcite_loot::tool_matches(test, weapon))) {
                return false;
            }
            let mut left: Vec<&EntityFacts> = victims.iter().collect();
            for condition in wanted {
                match left.iter().position(|facts| entity_conditions_hold(std::slice::from_ref(condition), (facts, origin, level))) {
                    Some(found) => {
                        left.remove(found);
                    }
                    None => return false,
                }
            }
            unique_entity_types.matches(kinds.len() as i32)
        });
        self.award_all(matched, rewards);
    }

    pub fn villager_trade(&mut self, bought: &calcite_items::ItemStack, traded: &Interaction, rewards: &mut Rewards) {
        let place = (&traded.entity, traded.origin, traded.level);
        let matched = self.registered_matching(&self.set.listeners.villager_trade, rewards, |trigger| {
            matches!(trigger, Trigger::VillagerTrade { item, villager } if item_match(item, bought) && entity_conditions_hold(villager, place))
        });
        self.award_all(matched, rewards);
    }

    pub fn cured_zombie_villager(&mut self, zombie: &Interaction, villager: &EntityFacts, rewards: &mut Rewards) {
        let zombie_place = (&zombie.entity, zombie.origin, zombie.level);
        let villager_place = (villager, zombie.origin, zombie.level);
        let matched = self.registered_matching(&self.set.listeners.cured_zombie_villager, rewards, |trigger| {
            matches!(trigger, Trigger::CuredZombieVillager { zombie, villager } if entity_conditions_hold(zombie, zombie_place) && entity_conditions_hold(villager, villager_place))
        });
        self.award_all(matched, rewards);
    }

    pub fn summoned_entity(&mut self, summoned: &Interaction, rewards: &mut Rewards) {
        let place = (&summoned.entity, summoned.origin, summoned.level);
        let matched = self.registered_matching(&self.set.listeners.summoned_entity, rewards, |trigger| {
            matches!(trigger, Trigger::SummonedEntity(entity) if entity_conditions_hold(entity, place))
        });
        self.award_all(matched, rewards);
    }

    pub fn effects_changed(&mut self, active: &[calcite_loot::EffectFacts], source: Option<(&EntityFacts, [f64; 3], &Level)>, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.effects_changed, rewards, |trigger| {
            let Trigger::EffectsChanged { effects, source: wanted } = trigger else {
                return false;
            };
            effects.as_ref().is_none_or(|tests| calcite_loot::effects_hold(tests, active))
                && (wanted.is_empty() || source.is_some_and(|place| entity_conditions_hold(wanted, place)))
        });
        self.award_all(matched, rewards);
    }

    pub fn fall_after_explosion(&mut self, (impact, position): ([f64; 3], [f64; 3]), cause: Option<&EntityFacts>, rewards: &mut Rewards) {
        let level = rewards.here;
        let matched = self.registered_matching(&self.set.listeners.fall_after_explosion, rewards, |trigger| {
            let Trigger::FallAfterExplosion { travel, cause: wanted } = trigger else {
                return false;
            };
            super::triggers::travelled(travel, (impact, position), level)
                && (wanted.is_empty() || cause.is_some_and(|cause| entity_conditions_hold(wanted, (cause, position, level))))
        });
        self.award_all(matched, rewards);
    }

    pub fn bred_animals(&mut self, [parent, partner]: [&EntityFacts; 2], child: Option<&EntityFacts>, (origin, level): ([f64; 3], &Level), rewards: &mut Rewards) {
        let holds = |wanted: &[calcite_loot::LootCondition], facts: &EntityFacts| wanted.is_empty() || entity_conditions_hold(wanted, (facts, origin, level));
        let matched = self.registered_matching(&self.set.listeners.bred_animals, rewards, |trigger| {
            let Trigger::BredAnimals { parent: first, partner: second, child: young } = trigger else {
                return false;
            };
            (young.is_empty() || child.is_some_and(|child| holds(young, child)))
                && (holds(first, parent) && holds(second, partner) || holds(first, partner) && holds(second, parent))
        });
        self.award_all(matched, rewards);
    }

    pub fn lightning_strike(&mut self, (bolt, bystanders): (&EntityFacts, &[EntityFacts]), (origin, level): ([f64; 3], &Level), rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.lightning_strike, rewards, |trigger| {
            let Trigger::LightningStrike { lightning, bystander } = trigger else {
                return false;
            };
            entity_conditions_hold(lightning, (bolt, origin, level))
                && (bystander.is_empty() || bystanders.iter().any(|seen| entity_conditions_hold(bystander, (seen, origin, level))))
        });
        self.award_all(matched, rewards);
    }

    pub fn tame_animal(&mut self, tamed: &Interaction, rewards: &mut Rewards) {
        let place = (&tamed.entity, tamed.origin, tamed.level);
        let matched = self.registered_matching(&self.set.listeners.tame_animal, rewards, |trigger| {
            matches!(trigger, Trigger::TameAnimal(entity) if entity_conditions_hold(entity, place))
        });
        self.award_all(matched, rewards);
    }
}
