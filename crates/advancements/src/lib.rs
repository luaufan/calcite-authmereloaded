mod decode;
mod definition;
mod display;
mod layout;
mod listeners;
mod requirements;
mod tree;
mod triggers;
mod validate;
mod wire;

use std::sync::{Arc, RwLock};

use calcite_data::vanilla_pack_files;
use calcite_java::json::{JsonElement, parse_strict};
use calcite_loot::LootData;
use calcite_loot::decode::LootDecoder;

pub use decode::Decoded;
pub use definition::{
    AdvancementDefinition, AdvancementDisplay, AdvancementSet, Criterion, HurtCriterion, InventoryChange, Key,
    KillCriterion, Rewards, Travel, Trigger,
};
pub use listeners::Listeners;
pub use tree::Built;

pub const ADVANCEMENTS: &str = "minecraft:advancement";

static CURRENT: RwLock<Option<Arc<AdvancementSet>>> = RwLock::new(None);

pub fn decode(input: &JsonElement, decoder: &LootDecoder) -> Result<Decoded, String> {
    decode::advancement(input, decoder)
}

pub fn validation_report(advancement: &Decoded, data: &LootData) -> Option<String> {
    validate::report(&advancement.criteria, data)
}

pub fn build(entries: Vec<(String, Decoded)>) -> Built {
    tree::build(entries)
}

pub fn advancements() -> Arc<AdvancementSet> {
    CURRENT.read().expect("the advancement lock is never poisoned").clone().expect("advancements are loaded before use")
}

pub fn install_advancements(set: AdvancementSet) {
    *CURRENT.write().expect("the advancement lock is never poisoned") = Some(Arc::new(set));
}

pub fn load_vanilla() {
    let decoder = LootDecoder::default();
    let prefix = "advancement/";
    let mut entries = Vec::new();
    for file in vanilla_pack_files().iter().filter(|file| file.path.starts_with(prefix)) {
        let path = file.path.strip_prefix(prefix).and_then(|path| path.strip_suffix(".json")).unwrap_or(file.path);
        let id = format!("{}:{path}", file.namespace);
        let text = file.text().unwrap_or_else(|error| panic!("cannot read vanilla's {id}: {error}"));
        let json = parse_strict(&text).unwrap_or_else(|error| panic!("vanilla's {id} is not JSON: {}", error.cause()));
        match decode(&json, &decoder) {
            Ok(decoded) => entries.push((id, decoded)),
            Err(message) => panic!("vanilla's advancement {id} does not decode: {message}"),
        }
    }
    install_advancements(build(entries).set);
}
