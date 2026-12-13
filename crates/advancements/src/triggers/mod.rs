mod combat;
mod parts;
mod unfired;

use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields};
use calcite_data::IntBounds;
use calcite_java::json::JsonElement;
use calcite_loot::decode::LootDecoder;
use calcite_loot::decode::holders::{identifier, owned_slice};
use calcite_loot::decode::{positive_int, tool_test};

use crate::definition::{Instance, InventoryChange, Travel, Trigger};
use parts::{block_set, condition, ints, item};

pub use parts::named_list;

const TRIGGER_TYPES: &str = "minecraft:trigger_type";
const RECIPES: &str = "minecraft:recipe";
const STATE_EXCEPTION: &str = "java.lang.IllegalStateException: ";
const LOOT_TABLES: &str = "minecraft:loot_table";
const ROOT: &str = "minecraft:root";

pub fn criterion<'a>(input: &'a JsonElement, decoder: &LootDecoder) -> DataResult<'a, Instance> {
    json::map(input).flat_map(|members| match json::get(members, "trigger") {
        None => DataResult::error(move || format!("Missing \"trigger\" in: MapLike[{}]", json::object_text(members))),
        Some(kind) => identifier(kind).flat_map(move |kind| {
            if calcite_data::registry(TRIGGER_TYPES).and_then(|kinds| kinds.id_of(&kind)).is_none() {
                return DataResult::error(move || format!("Unknown registry key in ResourceKey[{ROOT} / {TRIGGER_TYPES}]: {kind}"));
            }
            match json::get(members, "conditions") {
                None => typed(&kind, &[], decoder),
                Some(conditions) => json::map(conditions).flat_map(|conditions| typed(&kind, conditions, decoder)),
            }
        }),
    })
}

fn typed<'a>(kind: &str, members: &'a Members, decoder: &LootDecoder) -> DataResult<'a, Instance> {
    let name = unfired::static_name(kind.strip_prefix("minecraft:").unwrap_or(kind));
    let mut fields = Fields::new();
    let player = match name {
        "impossible" | "location" => Some(None),
        _ if unfired::is_unfired(name) => {
            unfired::validate_condition(&mut fields, members, "player", decoder);
            Some(None)
        }
        _ => condition(&mut fields, members, "player", decoder),
    };
    let trigger = match name {
        "impossible" => Some(Trigger::Impossible),
        "location" => condition(&mut fields, members, "player", decoder).map(Trigger::Location),
        "using_item" => fields.take(json::optional_field(members, "item", tool_test)).map(Trigger::UsingItem),
        "tick" | "slept_in_bed" | "avoid_vibration" | "started_riding" | "hero_of_the_village" | "voluntary_exile" => {
            Some(match name {
                "tick" => Trigger::Tick,
                "slept_in_bed" => Trigger::SleptInBed,
                "started_riding" => Trigger::StartedRiding,
                "hero_of_the_village" => Trigger::HeroOfTheVillage,
                "voluntary_exile" => Trigger::VoluntaryExile,
                _ => Trigger::AvoidVibration,
            })
        }
        "recipe_unlocked" => {
            fields.take(json::field(members, "recipes", |input| named_list(input, RECIPES, decoder, inline_recipe))).map(Trigger::RecipeUnlocked)
        }
        "recipe_crafted" | "crafter_recipe_crafted" => recipe_crafted(&mut fields, members, decoder, name),
        "inventory_changed" => inventory_changed(&mut fields, members),
        "consume_item" | "shot_crossbow" | "used_totem" | "filled_bucket" | "fishing_rod_hooked" => held_item(&mut fields, members, decoder, name),
        "item_used_on_block" | "placed_block" | "any_block_use" | "default_block_use" | "allay_drop_item_on_block" => {
            condition(&mut fields, members, "location", decoder).map(|criterion| match name {
                "item_used_on_block" => Trigger::ItemUsedOnBlock(criterion),
                "placed_block" => Trigger::PlacedBlock(criterion),
                "allay_drop_item_on_block" => Trigger::AllayDropItemOnBlock(criterion),
                "any_block_use" => Trigger::AnyBlockUse(criterion),
                _ => Trigger::DefaultBlockUse(criterion),
            })
        }
        "player_interacted_with_entity" | "thrown_item_picked_up_by_entity" => {
            let item = item(&mut fields, members, "item");
            let entity = condition(&mut fields, members, "entity", decoder);
            item.zip(entity).map(|(item, entity)| {
                let entity = owned_slice(entity.into_iter().collect());
                match name {
                    "player_interacted_with_entity" => Trigger::InteractedWithEntity { item, entity },
                    _ => Trigger::ThrownItemPickedUpByEntity { item, entity },
                }
            })
        }
        "thrown_item_picked_up_by_player" | "player_sheared_equipment" => {
            let item = fields.take(json::optional_field(members, "item", tool_test));
            let entity = condition(&mut fields, members, "entity", decoder);
            item.zip(entity).map(|(item, entity)| {
                let entity = owned_slice(entity.into_iter().collect());
                match name {
                    "player_sheared_equipment" => Trigger::ShearedEquipment { item, entity },
                    _ => Trigger::ThrownItemPickedUpByPlayer { item, entity },
                }
            })
        }
        "killed_by_arrow" => {
            let victims = fields.take(json::defaulted_field(members, "victims", Vec::new, |input| json::list(input, |victim| decoder.condition(victim))));
            let unique_entity_types = fields.take(ints(members, "unique_entity_types"));
            let weapon = fields.take(json::optional_field(members, "fired_from_weapon", tool_test));
            victims.zip(unique_entity_types).zip(weapon).map(|((victims, unique_entity_types), fired_from_weapon)| Trigger::KilledByArrow {
                victims: owned_slice(victims),
                unique_entity_types,
                fired_from_weapon,
            })
        }
        "villager_trade" => {
            let villager = condition(&mut fields, members, "villager", decoder);
            let item = item(&mut fields, members, "item");
            item.zip(villager).map(|(item, villager)| Trigger::VillagerTrade { item, villager: owned_slice(villager.into_iter().collect()) })
        }
        "bred_animals" => {
            let parent = condition(&mut fields, members, "parent", decoder);
            let partner = condition(&mut fields, members, "partner", decoder);
            let child = condition(&mut fields, members, "child", decoder);
            let slice = |found: Option<calcite_loot::LootCondition>| owned_slice(found.into_iter().collect());
            parent.zip(partner).zip(child).map(|((parent, partner), child)| Trigger::BredAnimals { parent: slice(parent), partner: slice(partner), child: slice(child) })
        }
        "item_durability_changed" => {
            let item = fields.take(json::optional_field(members, "item", tool_test));
            let durability = fields.take(ints(members, "durability"));
            let delta = fields.take(ints(members, "delta"));
            item.zip(durability).zip(delta).map(|((item, durability), delta)| Trigger::ItemDurabilityChanged { item, durability, delta })
        }
        "used_ender_eye" => fields.take(parts::doubles(members, "distance")).map(Trigger::UsedEnderEye),
        "bee_nest_destroyed" => {
            let blocks = fields.take(json::optional_field(members, "blocks", block_set));
            let state = fields.take(json::optional_field(members, "state", calcite_loot::decode::state_properties));
            let item = fields.take(json::optional_field(members, "item", tool_test));
            let bees = fields.take(ints(members, "num_bees_inside"));
            blocks.zip(state).zip(item).zip(bees).map(|(((blocks, state), item), bees)| Trigger::BeeNestDestroyed {
                block: calcite_loot::BlockTest { blocks, properties: owned_slice(state.unwrap_or_default()), ..calcite_loot::BlockTest::default() },
                item,
                bees,
            })
        }
        "cured_zombie_villager" => {
            let zombie = condition(&mut fields, members, "zombie", decoder);
            let villager = condition(&mut fields, members, "villager", decoder);
            zombie.zip(villager).map(|(zombie, villager)| Trigger::CuredZombieVillager {
                zombie: owned_slice(zombie.into_iter().collect()),
                villager: owned_slice(villager.into_iter().collect()),
            })
        }
        "tame_animal" => {
            condition(&mut fields, members, "entity", decoder).map(|entity| Trigger::TameAnimal(owned_slice(entity.into_iter().collect())))
        }
        "levitation" => {
            let distance = fields.take(json::optional_field(members, "distance", calcite_loot::decode::distance));
            let duration = fields.take(ints(members, "duration"));
            distance.zip(duration).map(|(distance, duration)| Trigger::Levitation { distance, duration })
        }
        "effects_changed" => {
            let effects = fields.take(json::optional_field(members, "effects", calcite_loot::decode::effects_predicate));
            let source = condition(&mut fields, members, "source", decoder);
            effects.zip(source).map(|(effects, source)| Trigger::EffectsChanged { effects: effects.map(owned_slice), source: owned_slice(source.into_iter().collect()) })
        }
        "lightning_strike" => {
            let lightning = condition(&mut fields, members, "lightning", decoder);
            let bystander = condition(&mut fields, members, "bystander", decoder);
            lightning.zip(bystander).map(|(lightning, bystander)| Trigger::LightningStrike {
                lightning: owned_slice(lightning.into_iter().collect()),
                bystander: owned_slice(bystander.into_iter().collect()),
            })
        }
        "summoned_entity" => {
            condition(&mut fields, members, "entity", decoder).map(|entity| Trigger::SummonedEntity(owned_slice(entity.into_iter().collect())))
        }
        "player_killed_entity" | "entity_killed_player" | "kill_mob_near_sculk_catalyst" => {
            combat::kill(&mut fields, members, decoder).map(|criterion| match name {
                "player_killed_entity" => Trigger::KilledEntity(criterion),
                "entity_killed_player" => Trigger::KilledByEntity(criterion),
                _ => Trigger::KillMobNearSculkCatalyst(criterion),
            })
        }
        "enchanted_item" => {
            let item = item(&mut fields, members, "item");
            let levels = fields.take(ints(members, "levels"));
            item.zip(levels).map(|(item, levels)| Trigger::EnchantedItem { item, levels })
        }
        "brewed_potion" => fields.take(json::optional_field(members, "potion", calcite_loot::decode::potions_predicate)).map(Trigger::BrewedPotion),
        "construct_beacon" => {
            fields.take(ints(members, "level")).map(Trigger::ConstructBeacon)
        }
        "enter_block" | "slide_down_block" => {
            let blocks = fields.take(json::optional_field(members, "blocks", block_set));
            let state = fields.take(json::optional_field(members, "state", calcite_loot::decode::state_properties));
            let test = blocks.zip(state).map(|(blocks, state)| calcite_loot::BlockTest { blocks, properties: owned_slice(state.unwrap_or_default()), ..calcite_loot::BlockTest::default() });
            test.map(if name == "enter_block" { Trigger::EnterBlock } else { Trigger::SlideDownBlock })
        }
        "changed_dimension" => {
            let from = fields.take(json::optional_field(members, "from", identifier));
            let to = fields.take(json::optional_field(members, "to", identifier));
            from.zip(to).map(|(from, to)| Trigger::ChangedDimension { from: from.map(Into::into), to: to.map(Into::into) })
        }
        "nether_travel" => travel(&mut fields, members).map(Trigger::NetherTravel),
        "fall_from_height" => travel(&mut fields, members).map(Trigger::FallFromHeight),
        "ride_entity_in_lava" => travel(&mut fields, members).map(Trigger::RideEntityInLava),
        "fall_after_explosion" => {
            let travel = travel(&mut fields, members);
            let cause = condition(&mut fields, members, "cause", decoder);
            travel.zip(cause).map(|(travel, cause)| Trigger::FallAfterExplosion { travel, cause: owned_slice(cause.into_iter().collect()) })
        }
        "target_hit" => {
            let signal = fields.take(ints(members, "signal_strength"));
            let projectile = condition(&mut fields, members, "projectile", decoder);
            signal.zip(projectile).map(|(signal, projectile)| Trigger::TargetHit { signal, projectile })
        }
        "player_generates_container_loot" => {
            fields.take(json::field(members, "loot_tables", |input| named_list(input, LOOT_TABLES, decoder, |table| decoder.listed_table(table).map(|_| ())))).map(Trigger::GeneratesContainerLoot)
        }
        "player_hurt_entity" | "entity_hurt_player" => {
            let damage = fields.take(json::optional_field(members, "damage", |input| combat::hurt(input, decoder))).map(|damage| Box::new(damage.unwrap_or_else(combat::any_hurt)));
            if name == "entity_hurt_player" {
                damage.map(Trigger::EntityHurtPlayer)
            } else {
                let entity = condition(&mut fields, members, "entity", decoder);
                damage.zip(entity).map(|(damage, entity)| Trigger::PlayerHurtEntity { damage, entity })
            }
        }
        "channeled_lightning" => {
            let victims = fields.take(json::defaulted_field(members, "victims", Vec::new, |input| json::list(input, |victim| decoder.condition(victim))));
            victims.map(|victims| Trigger::ChanneledLightning(owned_slice(victims)))
        }
        "spear_mobs" => {
            fields.take(json::optional_field(members, "count", positive_int)).map(Trigger::SpearMobs)
        }
        _ => unfired::unfired(&mut fields, members, decoder, name).map(Trigger::Unfired),
    };
    fields.finish(|| Some(Instance { trigger: trigger?, player: player? }))
}

fn inline_recipe(input: &JsonElement) -> DataResult<'_, ()> {
    match calcite_recipes::decode(input) {
        Ok(_) => DataResult::Success(()),
        Err(exception) => {
            let message = exception.join("
");
            DataResult::error(move || message.strip_prefix(STATE_EXCEPTION).unwrap_or(&message).to_owned())
        }
    }
}

fn recipe_crafted<'a>(fields: &mut Fields<'a>, members: &'a Members, decoder: &LootDecoder, name: &'static str) -> Option<Trigger> {
    let recipes = fields.take(json::field(members, "recipes", |input| named_list(input, RECIPES, decoder, inline_recipe)));
    let ingredients = fields.take(json::defaulted_field(members, "ingredients", Vec::new, |input| json::list(input, tool_test)));
    recipes.zip(ingredients).map(|(recipes, ingredients)| {
        let ingredients = owned_slice(ingredients);
        match name {
            "crafter_recipe_crafted" => Trigger::CrafterRecipeCrafted { recipes, ingredients },
            _ => Trigger::RecipeCrafted { recipes, ingredients },
        }
    })
}

fn inventory_changed<'a>(fields: &mut Fields<'a>, members: &'a Members) -> Option<Trigger> {
    let slots = fields.take(json::optional_field(members, "slots", json::map).flat_map(|slots| match slots {
        None => DataResult::Success(None),
        Some(slots) => slot_counts(slots).map(Some),
    }));
    let items = fields.take(json::defaulted_field(members, "items", Vec::new, |input| json::list(input, tool_test)));
    slots.zip(items).map(|(slots, items)| {
        let [occupied, full, empty] = slots.unwrap_or([IntBounds::ANY; 3]);
        Trigger::InventoryChanged(InventoryChange { occupied, full, empty, items: owned_slice(items) })
    })
}

fn slot_counts(slots: &Members) -> DataResult<'_, [IntBounds; 3]> {
    let mut fields = Fields::new();
    let occupied = fields.take(ints(slots, "occupied"));
    let full = fields.take(ints(slots, "full"));
    let empty = fields.take(ints(slots, "empty"));
    fields.finish(|| Some([occupied?, full?, empty?]))
}

fn held_item<'a>(fields: &mut Fields<'a>, members: &'a Members, decoder: &LootDecoder, name: &'static str) -> Option<Trigger> {
    if name == "fishing_rod_hooked" {
        let rod = item(fields, members, "rod");
        let entity = condition(fields, members, "entity", decoder);
        let caught = item(fields, members, "item");
        return rod.zip(entity).zip(caught).map(|((rod, entity), item)| Trigger::FishingRodHooked { rod, entity, item });
    }
    let item = item(fields, members, "item")?;
    Some(match name {
        "consume_item" => Trigger::ConsumeItem(item),
        "shot_crossbow" => Trigger::ShotCrossbow(item),
        "used_totem" => Trigger::UsedTotem(item),
        _ => Trigger::FilledBucket(item),
    })
}

fn travel<'a>(fields: &mut Fields<'a>, members: &'a Members) -> Option<Box<Travel>> {
    let start = fields.take(json::optional_field(members, "start_position", calcite_loot::decode::location));
    let distance = fields.take(json::optional_field(members, "distance", calcite_loot::decode::distance));
    start.zip(distance).map(|(start, distance)| Box::new(Travel { start, distance }))
}
