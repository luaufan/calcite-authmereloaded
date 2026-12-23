use calcite_advancements::{Key, Travel, Trigger};
use calcite_data::recipes;
use calcite_items::ItemStack;
use calcite_loot::{EntityFacts, LootCondition};

use super::kills::entity_conditions_hold;
use super::listeners::{InventoryContents, ingredients_match, inventory_matches, item_match};
use super::{PlayerAdvancements, Rewards};

fn enters(trigger: &Trigger, state: calcite_data::BlockState) -> bool {
    matches!(trigger, Trigger::EnterBlock(test) if calcite_loot::state_matches(test, state))
}

impl PlayerAdvancements {
    pub fn awaits_tick(&self) -> bool {
        !self.registered(&self.set.listeners.tick).is_empty()
    }

    pub fn tick(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.tick, rewards);
    }

    pub fn levitation(&mut self, start: [f64; 3], position: [f64; 3], duration: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.levitation, rewards, |trigger| {
            matches!(trigger, Trigger::Levitation { distance, duration: wanted }
                if distance.as_ref().is_none_or(|distance| calcite_loot::distance_matches(distance, start, position)) && wanted.matches(duration))
        });
        self.award_all(matched, rewards);
    }

    pub fn enchanted_item(&mut self, enchanted: &ItemStack, cost: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.enchanted_item, rewards, |trigger| {
            matches!(trigger, Trigger::EnchantedItem { item, levels } if item_match(item, enchanted) && levels.matches(cost))
        });
        self.award_all(matched, rewards);
    }

    pub fn brewed_potion(&mut self, taken: &ItemStack, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.brewed_potion, rewards, |trigger| matches!(trigger, Trigger::BrewedPotion(potion) if item_match(potion, taken)));
        self.award_all(matched, rewards);
    }

    pub fn slept_in_bed(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.slept_in_bed, rewards);
    }

    pub fn started_riding(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.started_riding, rewards);
    }

    pub fn using_item(&mut self, stack: &ItemStack, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.using_item, rewards, |trigger| matches!(trigger, Trigger::UsingItem(wanted) if item_match(wanted, stack)));
        self.award_all(matched, rewards);
    }

    pub fn item_durability_changed(&mut self, stack: &ItemStack, damage: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.item_durability_changed, rewards, |trigger| {
            matches!(trigger, Trigger::ItemDurabilityChanged { item, durability, delta }
                if item_match(item, stack)
                    && durability.matches(stack.max_damage_or_zero() - damage)
                    && delta.matches(stack.damage_value() - damage))
        });
        self.award_all(matched, rewards);
    }

    pub fn used_ender_eye(&mut self, [x, _, z]: [f64; 3], feature: [i32; 3], rewards: &mut Rewards) {
        let (xd, zd) = (x - f64::from(feature[0]), z - f64::from(feature[2]));
        let distance = xd * xd + zd * zd;
        let matched = self.registered_matching(&self.set.listeners.used_ender_eye, rewards, |trigger| matches!(trigger, Trigger::UsedEnderEye(bounds) if bounds.matches_sqr(distance)));
        self.award_all(matched, rewards);
    }

    pub fn bee_nest_destroyed(&mut self, state: calcite_data::BlockState, tool: &ItemStack, bees: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.bee_nest_destroyed, rewards, |trigger| {
            matches!(trigger, Trigger::BeeNestDestroyed { block, item, bees: wanted }
                if calcite_loot::state_matches(block, state) && item_match(item, tool) && wanted.matches(bees))
        });
        self.award_all(matched, rewards);
    }

    pub fn avoid_vibration(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.avoid_vibration, rewards);
    }

    pub fn hero_of_the_village(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.hero_of_the_village, rewards);
    }

    pub fn voluntary_exile(&mut self, rewards: &mut Rewards) {
        self.award_listening(|set| &set.listeners.voluntary_exile, rewards);
    }

    fn award_listening(&mut self, keys: impl Fn(&calcite_advancements::AdvancementSet) -> &Vec<Key>, rewards: &mut Rewards) {
        let matched = self.registered_matching(keys(&self.set), rewards, |_| true);
        self.award_all(matched, rewards);
    }

    pub fn slide_down_block(&mut self, state: calcite_data::BlockState, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.slide_down_block, rewards, |trigger| {
            matches!(trigger, Trigger::SlideDownBlock(test) if calcite_loot::state_matches(test, state))
        });
        self.award_all(matched, rewards);
    }

    pub fn watches_entering(&self, state: calcite_data::BlockState) -> bool {
        self.registered.enter_block.iter().any(|&key| self.listening(key) && enters(self.set.trigger(key), state))
    }

    pub fn enter_block(&mut self, state: calcite_data::BlockState, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.enter_block, rewards, |trigger| enters(trigger, state));
        self.award_all(matched, rewards);
    }

    pub fn changed_dimension(&mut self, from: &str, to: &str, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.changed_dimension, rewards, |trigger| {
            matches!(trigger, Trigger::ChangedDimension { from: wanted_from, to: wanted_to }
                if wanted_from.as_deref().is_none_or(|name| name == from) && wanted_to.as_deref().is_none_or(|name| name == to))
        });
        self.award_all(matched, rewards);
    }

    pub fn generates_container_loot(&mut self, table: &str, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.generates_container_loot, rewards, |trigger| {
            matches!(trigger, Trigger::GeneratesContainerLoot(wanted) if wanted.iter().any(|wanted| &**wanted == table))
        });
        self.award_all(matched, rewards);
    }

    pub fn nether_travel(&mut self, entered: [f64; 3], position: [f64; 3], rewards: &mut Rewards) {
        let level = rewards.here;
        let matched = self.registered_matching(&self.set.listeners.nether_travel, rewards, |trigger| {
            matches!(trigger, Trigger::NetherTravel(travel) if travelled(travel, (entered, position), level))
        });
        self.award_all(matched, rewards);
    }

    pub fn fall_from_height(&mut self, start: [f64; 3], position: [f64; 3], rewards: &mut Rewards) {
        let level = rewards.here;
        let matched = self.registered_matching(&self.set.listeners.fall_from_height, rewards, |trigger| {
            matches!(trigger, Trigger::FallFromHeight(travel) if travelled(travel, (start, position), level))
        });
        self.award_all(matched, rewards);
    }

    pub fn ride_entity_in_lava(&mut self, start: [f64; 3], position: [f64; 3], rewards: &mut Rewards) {
        let level = rewards.here;
        let matched = self.registered_matching(&self.set.listeners.ride_entity_in_lava, rewards, |trigger| {
            matches!(trigger, Trigger::RideEntityInLava(travel) if travelled(travel, (start, position), level))
        });
        self.award_all(matched, rewards);
    }

    pub fn target_hit(&mut self, signal: i32, projectile: Option<&EntityFacts>, rewards: &mut Rewards) {
        let (origin, level) = (rewards.position, rewards.here);
        let matched = self.registered_matching(&self.set.listeners.target_hit, rewards, |trigger| {
            matches!(trigger, Trigger::TargetHit { signal: strength, projectile: wanted }
                if strength.matches(signal)
                    && wanted.as_ref().is_none_or(|wanted| projectile.is_some_and(|projectile| entity_conditions_hold(std::slice::from_ref(wanted), (projectile, origin, level)))))
        });
        self.award_all(matched, rewards);
    }

    pub fn construct_beacon(&mut self, levels: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.construct_beacon, rewards, |trigger| {
            matches!(trigger, Trigger::ConstructBeacon(level) if level.matches(levels))
        });
        self.award_all(matched, rewards);
    }

    pub fn inventory_changed(&mut self, inventory: &InventoryContents, changed: &ItemStack, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.inventory, rewards, |trigger| {
            matches!(trigger, Trigger::InventoryChanged(change) if inventory_matches(change, inventory, changed))
        });
        self.award_all(matched, rewards);
    }

    pub fn consume_item(&mut self, stack: &ItemStack, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.consume, rewards, |trigger| matches!(trigger, Trigger::ConsumeItem(wanted) if item_match(wanted, stack)));
        self.award_all(matched, rewards);
    }

    pub fn fishing_rod_hooked(&mut self, hooked: &Hooked, rewards: &mut Rewards) {
        let (origin, level) = (rewards.position, rewards.here);
        let matched = self.matching(&self.registered.fishing, rewards, |trigger| {
            let Trigger::FishingRodHooked { rod, entity, item } = trigger else {
                return false;
            };
            item_match(rod, hooked.rod)
                && entity.as_ref().is_none_or(|entity| hooked.entity.is_some_and(|facts| entity_conditions_hold(std::slice::from_ref(entity), (facts, origin, level))))
                && item.as_ref().is_none_or(|test| {
                    hooked.item.is_some_and(|stack| calcite_loot::tool_matches(test, stack)) || hooked.caught.iter().any(|stack| calcite_loot::tool_matches(test, stack))
                })
        });
        self.award_all(matched, rewards);
    }

    pub fn shot_crossbow(&mut self, weapon: &ItemStack, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.crossbow, rewards, |trigger| matches!(trigger, Trigger::ShotCrossbow(wanted) if item_match(wanted, weapon)));
        self.award_all(matched, rewards);
    }

    pub fn used_totem(&mut self, protection: &ItemStack, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.used_totem, rewards, |trigger| matches!(trigger, Trigger::UsedTotem(wanted) if item_match(wanted, protection)));
        self.award_all(matched, rewards);
    }

    pub fn filled_bucket(&mut self, filled: &ItemStack, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.filled_bucket, rewards, |trigger| matches!(trigger, Trigger::FilledBucket(wanted) if item_match(wanted, filled)));
        self.award_all(matched, rewards);
    }

    pub fn item_used_on_block(&mut self, here: &dyn Fn(&Option<LootCondition>) -> bool, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.used_on_block, rewards, |trigger| matches!(trigger, Trigger::ItemUsedOnBlock(location) if here(location)));
        self.award_all(matched, rewards);
    }

    pub fn allay_dropped_item(&mut self, here: &dyn Fn(&Option<LootCondition>) -> bool, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.allay_dropped, rewards, |trigger| matches!(trigger, Trigger::AllayDropItemOnBlock(location) if here(location)));
        self.award_all(matched, rewards);
    }

    pub fn placed_block(&mut self, here: &dyn Fn(&Option<LootCondition>) -> bool, rewards: &mut Rewards) {
        let matched = self.matching(&self.registered.placed_block, rewards, |trigger| matches!(trigger, Trigger::PlacedBlock(location) if here(location)));
        self.award_all(matched, rewards);
    }

    pub fn any_block_use(&mut self, here: &dyn Fn(&Option<LootCondition>) -> bool, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.any_block_use, rewards, |trigger| matches!(trigger, Trigger::AnyBlockUse(location) if here(location)));
        self.award_all(matched, rewards);
    }

    pub fn default_block_use(&mut self, here: &dyn Fn(&Option<LootCondition>) -> bool, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.default_block_use, rewards, |trigger| matches!(trigger, Trigger::DefaultBlockUse(location) if here(location)));
        self.award_all(matched, rewards);
    }

    pub(super) fn recipe_unlocked(&mut self, recipe: &str, rewards: &mut Rewards) {
        let keys = self.set.listeners.recipe_unlocked.get(recipe).cloned().unwrap_or_default();
        let matched = self.registered_matching(&keys, rewards, |_| true);
        self.award_all(matched, rewards);
    }

    pub fn crafter_recipe_crafted(&mut self, recipe: u16, used: &[ItemStack], rewards: &mut Rewards) {
        let name = recipes().recipe(recipe).name.clone();
        let keys = self.set.listeners.crafter_recipe_crafted.get(&*name).cloned().unwrap_or_default();
        let matched = self.registered_matching(&keys, rewards, |trigger| matches!(trigger, Trigger::CrafterRecipeCrafted { ingredients, .. } if ingredients_match(ingredients, used)));
        self.award_all(matched, rewards);
    }

    pub fn recipe_crafted(&mut self, name: &str, used: &[ItemStack], rewards: &mut Rewards) {
        let keys = self.set.listeners.recipe_crafted.get(name).cloned().unwrap_or_default();
        let matched = self.registered_matching(&keys, rewards, |trigger| matches!(trigger, Trigger::RecipeCrafted { ingredients, .. } if ingredients_match(ingredients, used)));
        self.award_all(matched, rewards);
    }
}

pub struct Hooked<'a> {
    pub rod: &'a ItemStack,
    pub entity: Option<&'a EntityFacts>,
    pub item: Option<&'a ItemStack>,
    pub caught: &'a [ItemStack],
}

pub(super) fn travelled(travel: &Travel, (start, position): ([f64; 3], [f64; 3]), level: &crate::world::Level) -> bool {
    travel.start.as_ref().is_none_or(|test| calcite_loot::location_matches(test, level, start))
        && travel.distance.as_ref().is_none_or(|test| calcite_loot::distance_matches(test, start, position))
}
