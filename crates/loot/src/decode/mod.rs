mod conditions;
mod context_functions;
mod entity_parts;
mod function_kinds;
mod functions;
pub mod holders;
mod inline;
mod item_edits;
mod locations;
mod numbers;
mod players;
mod predicates;
mod readers;
mod references;
mod slots;
mod table;

use calcite_codec::DataResult;
use calcite_data::{PackFile, vanilla_pack_files};
use crate::{LootCondition, LootData, LootFunction, LootTable, install_loot};
use calcite_java::json::{JsonElement, parse_strict};
use calcite_nbt::Tag;

pub use predicates::{damage_source, double_bounds, entity_predicate, int_bounds, json_tag, normalized, positive_int, potion_contents_test, potions_predicate, tool_test};
pub use entity_parts::effects as effects_predicate;
pub use function_kinds::text;
pub use locations::{location, state_properties};
pub use predicates::distance;
pub use references::PathCheck;
use references::References;

pub const LOOT_REGISTRIES: [&str; 6] = [
    "minecraft:loot_table",
    "minecraft:predicate",
    "minecraft:item_modifier",
    slots::SLOT_SOURCES,
    "minecraft:context_int_provider",
    "minecraft:context_float_provider",
];

#[derive(Default)]
pub struct LootDecoder {
    references: References,
}

impl LootDecoder {
    pub fn checking_paths(paths: PathCheck) -> LootDecoder {
        LootDecoder { references: References::checking_paths(paths) }
    }

    pub fn with_tags(self, tags: crate::LootTags) -> LootDecoder {
        LootDecoder { references: self.references.with_tags(tags) }
    }

    pub fn missing_tags(&self, registry: &str) -> Vec<String> {
        self.references.missing_tags(registry)
    }

    pub fn inline(paths: PathCheck) -> LootDecoder {
        LootDecoder { references: References::inline(paths) }
    }

    pub fn table(&self, id: &str, input: &JsonElement) -> Result<LootTable, String> {
        table::table(holders::owned_str(id), input, &self.references).into_result()
    }

    pub fn nested_tables<'a>(&self, input: &'a JsonElement) -> DataResult<'a, Vec<crate::NestedTable>> {
        table::nested_tables(input, &self.references)
    }

    pub fn listed_table<'a>(&self, input: &'a JsonElement) -> DataResult<'a, LootTable> {
        table::table(holders::owned_str(""), input, &self.references)
    }

    pub fn tag_members<'a>(&self, registry: &'static str, tag: &str) -> DataResult<'a, Vec<String>> {
        self.references.tag_members(registry, tag)
    }

    pub fn predicate(&self, input: &JsonElement) -> Result<LootCondition, String> {
        conditions::direct_condition(input, &self.references).into_result()
    }

    pub fn modifier(&self, input: &JsonElement) -> Result<LootFunction, String> {
        functions::direct_function(input, &self.references).into_result()
    }

    pub fn condition<'a>(&self, input: &'a JsonElement) -> DataResult<'a, LootCondition> {
        conditions::condition(input, &self.references)
    }

    pub fn entity_predicate<'a>(&self, input: &'a JsonElement) -> DataResult<'a, crate::EntityPredicate> {
        predicates::entity_predicate_with(input, &self.references)
    }

    pub fn damage_source<'a>(&self, input: &'a JsonElement) -> DataResult<'a, crate::DamageSourcePredicate> {
        predicates::damage_source_with(input, &self.references)
    }

    pub fn item_modifier<'a>(&self, input: &'a JsonElement) -> DataResult<'a, LootFunction> {
        functions::modifier(input, &self.references)
    }

    pub fn int_provider<'a>(&self, input: &'a JsonElement) -> DataResult<'a, crate::IntProvider> {
        numbers::int_provider(input, &self.references)
    }

    pub fn float_provider<'a>(&self, input: &'a JsonElement) -> DataResult<'a, crate::LootFloat> {
        numbers::float_provider(input, &self.references)
    }

    pub fn slot_source(&self, input: &JsonElement) -> Result<crate::SlotSource, String> {
        slots::typed(input, &self.references).into_result()
    }

    pub fn mention(&self, registry: &'static str, id: &str) {
        self.references.mention(registry, id);
    }

    pub fn text<'a>(&self, input: &'a JsonElement) -> DataResult<'a, Tag> {
        function_kinds::text(input)
    }

    pub fn reads(&self) -> crate::LootReads {
        self.references.reads()
    }

    pub fn with_local_reads<T>(&self, decode: impl FnOnce() -> T) -> (T, crate::LootReads) {
        self.references.take_local();
        let decoded = decode();
        (decoded, self.references.take_local().0)
    }

    pub fn note_inline_reads(&self) {
        crate::note_inline_reads(self.references.reads(), &self.references.queries());
    }

    pub fn queries(&self) -> crate::PlayerQueries {
        self.references.queries()
    }

    pub fn texts(&self) -> Vec<crate::SharedText> {
        self.references.texts()
    }

    pub fn unbound(&self, registry: &str, bound: impl Fn(&str) -> bool) -> Vec<String> {
        self.references.unbound(registry, bound)
    }

    pub fn decode(&self, registry: &str, id: &str, input: &JsonElement, data: &mut LootData) -> Result<(), String> {
        self.references.take_local();
        self.decode_element(registry, id, input, data)?;
        let (reads, referred) = self.references.take_local();
        data.element_reads.insert((registry.to_owned(), id.to_owned()), (reads, referred));
        Ok(())
    }

    fn decode_element(&self, registry: &str, id: &str, input: &JsonElement, data: &mut LootData) -> Result<(), String> {
        match registry {
            "minecraft:loot_table" => data.tables.push(self.table(id, input)?),
            "minecraft:predicate" => data.predicates.push((holders::owned_str(id), self.predicate(input)?)),
            slots::SLOT_SOURCES => data.slot_sources.push((holders::owned_str(id), self.slot_source(input)?)),
            numbers::INT_PROVIDERS => data.ints.push((holders::owned_str(id), numbers::direct(input, &self.references).into_result()?)),
            numbers::FLOAT_PROVIDERS => data.floats.push((holders::owned_str(id), numbers::direct(input, &self.references).into_result()?)),
            _ => data.modifiers.push((holders::owned_str(id), self.modifier(input)?)),
        }
        Ok(())
    }
}

pub fn registry_folder(registry: &str) -> &str {
    registry.strip_prefix("minecraft:").unwrap_or(registry)
}

pub fn load_vanilla() {
    let decoder = LootDecoder::default();
    let mut data = LootData::default();
    for registry in LOOT_REGISTRIES {
        let prefix = format!("{}/", registry_folder(registry));
        for file in vanilla_pack_files().iter().filter(|file| file.path.starts_with(&prefix)) {
            let id = vanilla_id(file, &prefix);
            let text = file.text().unwrap_or_else(|error| panic!("cannot read vanilla's {id}: {error}"));
            let json = parse_strict(&text).unwrap_or_else(|error| panic!("vanilla's {id} is not JSON: {}", error.cause()));
            if let Err(message) = decoder.decode(registry, &id, &json, &mut data) {
                panic!("vanilla's {registry} {id} does not decode: {message}");
            }
        }
    }
    data.reads = decoder.reads();
    data.queries = decoder.queries();
    data.texts = decoder.texts();
    install_loot(data);
}

fn vanilla_id(file: &PackFile, prefix: &str) -> String {
    let path = file.path.strip_prefix(prefix).and_then(|path| path.strip_suffix(".json")).unwrap_or(file.path);
    format!("{}:{path}", file.namespace)
}
