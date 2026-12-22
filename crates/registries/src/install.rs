use std::sync::{Once, OnceLock};

use calcite_data::{
    DamageScaling, DamageTypeData, DeathMessageType, VERSION_ID, install_attribute_defaults, install_biome_attributes, install_chat_types, install_damage_types, install_block_transformers, install_dimension_types, install_enchantments, install_timelines, install_instruments, install_jukebox_songs, install_sulfur_cube_archetypes, install_synchronized, install_variants, tags,
};

use crate::fast_items::{chat_types, instruments, jukebox_songs};

use crate::catalog::WORLD_REGISTRIES;
use crate::codecs::presets::PARAMETER_LIST_REGISTRY;
use crate::codecs::trial_spawner::TRIAL_SPAWNER_CONFIG;
use crate::encode::encode;
use calcite_nbt::Tag;
use crate::load::{LoadedRegistry, load};
use crate::text::plain;
use crate::value::Value;
use crate::vanilla::VanillaSource;

const DAMAGE_TYPE: &str = "minecraft:damage_type";
const DIMENSIONS: &str = "minecraft:dimension";
const PRESETS: &str = "minecraft:worldgen/world_preset";
const BIOMES: &str = "minecraft:worldgen/biome";
const TRIAL_SPAWNERS: &str = "minecraft:trial_spawner";
const HURT_SOUNDS: [(&str, &str); 6] = [
    ("hurt", "minecraft:entity.player.hurt"),
    ("thorns", "minecraft:entity.player.hurt"),
    ("drowning", "minecraft:entity.player.hurt_drown"),
    ("burning", "minecraft:entity.player.hurt_on_fire"),
    ("poking", "minecraft:entity.player.hurt_sweet_berry_bush"),
    ("freezing", "minecraft:entity.player.hurt_freeze"),
];

const READ_IN_PLAY: [&str; 10] = [
    DIMENSIONS,
    PRESETS,
    TRIAL_SPAWNERS,
    PARAMETER_LIST_REGISTRY,
    "minecraft:enchantment_provider",
    "minecraft:test_environment",
    "minecraft:test_instance",
    "minecraft:trade_set",
    "minecraft:villager_trade",
    "minecraft:worldgen/block_state_provider",
];

pub type Element = (String, Value);

static ELEMENTS: OnceLock<Vec<(&'static str, Vec<Element>)>> = OnceLock::new();

pub fn installed() -> bool {
    ELEMENTS.get().is_some()
}

pub fn elements(registry: &str) -> &'static [Element] {
    let installed = ELEMENTS.get().expect("the world registries are loaded before their elements are read");
    let (_, entries) = installed.iter().find(|(name, _)| *name == registry).unwrap_or_else(|| panic!("{registry} isn't in READ_IN_PLAY, so its elements were dropped after startup"));
    entries
}

pub fn raw_entries(registry: &str) -> Vec<(&'static str, &'static str)> {
    elements(registry).iter().map(|(id, value)| (id.as_str(), value.text())).collect()
}

pub fn trial_spawner_config(id: &str) -> Option<Tag> {
    let (_, config) = elements(TRIAL_SPAWNERS).iter().find(|(known, _)| known == id)?;
    Some(encode(&TRIAL_SPAWNER_CONFIG, config).into_java_order())
}

pub fn install(registries: &[LoadedRegistry]) {
    let elements = READ_IN_PLAY
        .iter()
        .map(|name| (*name, find(registries, name).entries.iter().map(|entry| (entry.id.clone(), entry.value.clone())).collect()))
        .collect();
    if ELEMENTS.set(elements).is_err() {
        panic!("the world registries are installed once per process");
    }
    let lists = |synced: bool| -> Vec<(&'static str, Vec<String>)> {
        registries
            .iter()
            .filter(|registry| registry.data.synced == synced)
            .map(|registry| (registry.data.name, registry.entries.iter().map(|entry| entry.id.clone()).collect()))
            .collect()
    };
    install_synchronized(lists(true), lists(false));
    install_damage_types(damage_types(find(registries, DAMAGE_TYPE)), &tags());
    install_variants(crate::fast_variants::variants(registries));
    install_chat_types(chat_types(find(registries, "minecraft:chat_type")));
    install_jukebox_songs(jukebox_songs(find(registries, "minecraft:jukebox_song")));
    install_instruments(instruments(find(registries, "minecraft:instrument")));
    install_timelines(crate::fast_timelines::timelines(find(registries, "minecraft:timeline")));
    install_enchantments(crate::fast_enchantments::enchantments(find(registries, "minecraft:enchantment")));
    install_block_transformers(crate::fast_transformers::transformers(find(registries, "minecraft:block_transformer")));
    calcite_data::install_block_sound_sets(crate::fast_sounds::block_sound_sets(find(registries, "minecraft:block_sound_set")));
    calcite_data::install_dispense_behaviors(crate::fast_dispensing::dispense_behaviors(find(registries, "minecraft:dispense_behavior")));
    install_sulfur_cube_archetypes(crate::fast_archetypes::archetypes(find(registries, "minecraft:sulfur_cube_archetype")));
    install_attribute_defaults(calcite_data::environment_attributes().iter().map(crate::fast_environment::default_value).collect());
    install_biome_attributes(find(registries, BIOMES).entries.iter().map(|entry| crate::fast_environment::attribute_map(entry.value.at(1))).collect());
    let (types, inline) = crate::fast_dimensions::dimension_types(find(registries, "minecraft:dimension_type"), level_stems(registries));
    install_dimension_types(types, inline, &tags());
}

pub fn level_stems(registries: &[LoadedRegistry]) -> impl Iterator<Item = &Value> {
    let found = |name: &str| registries.iter().find(|registry| registry.data.name == name).into_iter().flat_map(|registry| &registry.entries);
    let presets = found(PRESETS).flat_map(|preset| match preset.value.at(0) {
        Value::Map(stems) => stems.iter().map(|(_, stem)| stem).collect(),
        _ => Vec::new(),
    });
    found(DIMENSIONS).map(|entry| &entry.value).chain(presets)
}

pub fn vanilla_registries() -> &'static [LoadedRegistry] {
    static LOADED: OnceLock<Vec<LoadedRegistry>> = OnceLock::new();
    LOADED.get_or_init(|| {
        let source = VanillaSource { version: VERSION_ID.to_owned() };
        let Ok(registries) = load(&source, &WORLD_REGISTRIES, plain) else {
            panic!("the vanilla pack's world registries load");
        };
        registries
    })
}

pub fn install_vanilla() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| install(vanilla_registries()));
}

pub fn registry<'r>(registries: &'r [LoadedRegistry], name: &str) -> &'r LoadedRegistry {
    find(registries, name)
}

fn find<'r>(registries: &'r [LoadedRegistry], name: &str) -> &'r LoadedRegistry {
    registries.iter().find(|registry| registry.data.name == name).unwrap_or_else(|| panic!("{name} is a world registry"))
}

fn damage_types(registry: &LoadedRegistry) -> Vec<DamageTypeData> {
    registry
        .entries
        .iter()
        .map(|entry| {
            let value = &entry.value;
            let scaling = match value.at(1).text() {
                "never" => DamageScaling::Never,
                "when_caused_by_living_non_player" => DamageScaling::WhenCausedByLivingNonPlayer,
                _ => DamageScaling::Always,
            };
            let effects = value.at(3).text();
            let sound = HURT_SOUNDS.iter().find(|(name, _)| *name == effects).map_or(HURT_SOUNDS[0].1, |(_, sound)| sound);
            let death_message = match value.at(4).text() {
                "fall_variants" => DeathMessageType::FallVariants,
                "intentional_game_design" => DeathMessageType::IntentionalGameDesign,
                _ => DeathMessageType::Default,
            };
            DamageTypeData::new(entry.id.clone(), value.at(0).text().to_owned(), scaling, value.at(2).float(), sound, death_message)
        })
        .collect()
}
