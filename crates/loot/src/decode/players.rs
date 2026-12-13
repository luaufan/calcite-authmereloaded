use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Either, Fields, either};
use calcite_data::{DoubleBounds, IntBounds};
use calcite_java::json::JsonElement;

use crate::{AdvancementTest, INPUT_KEYS, LightningTest, PlayerTest, StatTest};

use super::holders::{by_name, dispatch, identifier, owned, owned_slice, owned_str};
use super::predicates::{double_bounds, entity_predicate_with, int_bounds};
use super::references::References;

const STAT_TYPES: &str = "minecraft:stat_type";
const GAME_MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const INPUTS: [&str; INPUT_KEYS] = ["forward", "backward", "left", "right", "jump", "sneak", "sprint"];

fn ints<'a>(members: &'a Members, key: &'static str) -> DataResult<'a, IntBounds> {
    json::optional_field(members, key, int_bounds).map(|found| {
        let (min, max) = found.unwrap_or((None, None));
        IntBounds { min, max }
    })
}

fn food(input: &JsonElement) -> DataResult<'_, (IntBounds, DoubleBounds)> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let level = fields.take(ints(members, "level"));
        let saturation = fields.take(json::optional_field(members, "saturation", double_bounds));
        fields.finish(|| Some((level?, saturation?.unwrap_or(DoubleBounds { min: None, max: None }))))
    })
}

fn game_mode(input: &JsonElement) -> DataResult<'_, u8> {
    json::string(input).flat_map(|name| match GAME_MODES.iter().position(|known| *known == name) {
        Some(index) => DataResult::Success(index as u8),
        None => {
            let name = name.to_owned();
            DataResult::error(move || format!("Unknown element name: {name}"))
        }
    })
}

fn stat(input: &JsonElement) -> DataResult<'_, StatTest> {
    dispatch(STAT_TYPES, input, |kind, members| {
        let kind = calcite_world::stat_types().id_of(kind).expect("dispatch checked the stat type");
        let values = calcite_world::stat_value_registry(kind);
        let mut fields = Fields::new();
        let value = fields.take(json::field(members, "stat", |value| by_name(values, value)));
        let range = fields.take(ints(members, "value"));
        fields.finish(|| Some(StatTest { kind, value: value? as usize, range: range? }))
    })
}

fn flags<'a>(input: &'a JsonElement, key: impl FnMut(&'a str) -> DataResult<'a, String>) -> DataResult<'a, Vec<(Box<str>, bool)>> {
    json::keyed_map(input, key, |_, value| json::boolean(value)).map(|found| found.into_iter().map(|(name, wanted)| (owned_str(&name), wanted)).collect())
}

fn resource_key(name: &str) -> DataResult<'_, String> {
    identifier(&JsonElement::String(name.to_owned())).detach()
}

fn advancement(input: &JsonElement) -> DataResult<'_, AdvancementTest> {
    either(json::boolean(input), || flags(input, |name| DataResult::Success(name.to_owned()))).map(|found| match found {
        Either::Left(done) => AdvancementTest::Done(done),
        Either::Right(criteria) => AdvancementTest::Criteria(owned_slice(criteria)),
    })
}

fn advancements(input: &JsonElement) -> DataResult<'_, Vec<(Box<str>, AdvancementTest)>> {
    json::keyed_map(input, resource_key, |_, value| advancement(value)).map(|found| found.into_iter().map(|(name, test)| (owned_str(&name), test)).collect())
}

fn input_test(input: &JsonElement) -> DataResult<'_, [Option<bool>; INPUT_KEYS]> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let keys = INPUTS.map(|key| fields.take(json::optional_field(members, key, json::boolean)));
        fields.finish(|| {
            let mut wanted = [None; INPUT_KEYS];
            for (slot, key) in wanted.iter_mut().zip(keys) {
                *slot = key?;
            }
            Some(wanted)
        })
    })
}

fn query(test: &PlayerTest, references: &References) {
    references.reads_player();
    for stat in &test.stats {
        references.query_stat(stat.kind, stat.value);
    }
    for (recipe, _) in &test.recipes {
        references.query_recipe(recipe);
    }
    for (name, wanted) in &test.advancements {
        let criteria = match wanted {
            AdvancementTest::Done(_) => Vec::new(),
            AdvancementTest::Criteria(criteria) => criteria.iter().map(|(criterion, _)| criterion.to_string()).collect(),
        };
        references.query_advancement(name, criteria);
    }
}

pub fn player<'a>(input: &'a JsonElement, references: &References) -> DataResult<'a, PlayerTest> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let level = fields.take(ints(members, "level"));
        let food = fields.take(json::optional_field(members, "food", food));
        let game_modes = fields.take(json::optional_field(members, "gamemode", |list| json::list(list, game_mode)));
        let stats = fields.take(json::optional_field(members, "stats", |list| json::list(list, stat)));
        let recipes = fields.take(json::optional_field(members, "recipes", |map| flags(map, resource_key)));
        let advancements = fields.take(json::optional_field(members, "advancements", advancements));
        let looking_at = fields.take(json::optional_field(members, "looking_at", |value| references.related(|| entity_predicate_with(value, references))));
        let input = fields.take(json::optional_field(members, "input", input_test));
        if looking_at.as_ref().is_some_and(Option::is_some) {
            references.reads_looking_at();
        }
        fields.finish(|| {
            let (food, saturation) = food?.unwrap_or((IntBounds::ANY, DoubleBounds { min: None, max: None }));
            let test = PlayerTest {
                level: level?,
                food,
                saturation,
                game_modes: game_modes?.map(owned_slice),
                stats: owned_slice(stats?.unwrap_or_default()),
                recipes: owned_slice(recipes?.unwrap_or_default()),
                advancements: owned_slice(advancements?.unwrap_or_default()),
                looking_at: looking_at?.map(owned),
                input: input?,
            };
            query(&test, references);
            Some(test)
        })
    })
}

pub fn lightning<'a>(input: &'a JsonElement, references: &References) -> DataResult<'a, LightningTest> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let fire = fields.take(ints(members, "blocks_set_on_fire"));
        let struck = fields.take(json::optional_field(members, "entity_struck", |value| references.related(|| entity_predicate_with(value, references))));
        fields.finish(|| {
            references.reads_lightning();
            Some(LightningTest { fire: fire?, struck: struck?.map(owned) })
        })
    })
}
