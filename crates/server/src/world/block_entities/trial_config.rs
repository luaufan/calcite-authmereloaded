use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use calcite_data::identifier;
use calcite_java::float_to_string;
use calcite_nbt::{Compound, Tag};
use calcite_registries::trial_spawner_config;

use super::trial_potentials::potentials;

const SPAWN_RANGE: &str = "spawn_range";
const TOTAL_MOBS: &str = "total_mobs";
const SIMULTANEOUS_MOBS: &str = "simultaneous_mobs";
const TOTAL_ADDED: &str = "total_mobs_added_per_player";
const SIMULTANEOUS_ADDED: &str = "simultaneous_mobs_added_per_player";
const TICKS_BETWEEN_SPAWN: &str = "ticks_between_spawn";
const SPAWN_POTENTIALS: &str = "spawn_potentials";
const LOOT_TABLES: &str = "loot_tables_to_eject";
const OMINOUS_DROPS: &str = "items_to_drop_when_ominous";
const DATA: &str = "data";
const WEIGHT: &str = "weight";
const ENTITY: &str = "entity";
const ID: &str = "id";
const CONSUMABLES: &str = "minecraft:spawners/trial_chamber/consumables";
const KEY: &str = "minecraft:spawners/trial_chamber/key";
const REGISTRY: &str = "minecraft:trial_spawner";
const NOT_A_NUMBER: &str = "Not a number";
const NOT_A_STRING: &str = "Not a string";
const DEFAULT_OMINOUS_DROPS: &str = "minecraft:spawners/trial_chamber/items_to_drop_when_ominous";

#[derive(Clone, Debug, PartialEq)]
pub struct TrialSpawnerConfig {
    spawn_range: i32,
    total_mobs: f32,
    simultaneous_mobs: f32,
    total_added: f32,
    simultaneous_added: f32,
    ticks_between_spawn: i32,
    spawn_potentials: Tag,
    loot_tables: Vec<(String, i32)>,
    ominous_drops: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfigHolder {
    Reference(String),
    Direct(Arc<TrialSpawnerConfig>),
}

impl Default for TrialSpawnerConfig {
    fn default() -> TrialSpawnerConfig {
        TrialSpawnerConfig {
            spawn_range: 4,
            total_mobs: 6.0,
            simultaneous_mobs: 2.0,
            total_added: 2.0,
            simultaneous_added: 1.0,
            ticks_between_spawn: 40,
            spawn_potentials: Tag::List(Vec::new()),
            loot_tables: vec![(CONSUMABLES.to_owned(), 1), (KEY.to_owned(), 1)],
            ominous_drops: DEFAULT_OMINOUS_DROPS.to_owned(),
        }
    }
}

impl Default for ConfigHolder {
    fn default() -> ConfigHolder {
        ConfigHolder::Direct(Arc::default())
    }
}

pub fn codec_int(tag: &Tag) -> Option<i32> {
    match *tag {
        Tag::Float(value) => Some(value as i32),
        Tag::Double(value) => Some(value as i32),
        _ => tag.int_value(),
    }
}

pub type Read<T> = Result<T, (Option<T>, String)>;

pub fn combined(errors: &[String]) -> Option<String> {
    (!errors.is_empty()).then(|| errors.iter().rev().cloned().collect::<Vec<_>>().join("; "))
}

pub(super) fn settled<T>(partial: Option<T>, errors: &[String]) -> Read<T> {
    match (combined(errors), partial) {
        (None, Some(value)) => Ok(value),
        (message, partial) => Err((partial, message.unwrap_or_default())),
    }
}

pub(super) fn failed<T>(message: impl Into<String>) -> Read<T> {
    Err((None, message.into()))
}

pub fn optional<T>(tag: &Compound, key: &str, default: T, errors: &mut Vec<String>, read: impl Fn(&Tag) -> Read<T>) -> T {
    match tag.get(key).map(read) {
        None => default,
        Some(Ok(value)) => value,
        Some(Err((partial, message))) => {
            errors.push(message);
            partial.unwrap_or(default)
        }
    }
}

pub fn ranged_int(range: std::ops::RangeInclusive<i32>) -> impl Fn(&Tag) -> Read<i32> {
    move |tag| match codec_int(tag) {
        None => failed(NOT_A_NUMBER),
        Some(value) if range.contains(&value) => Ok(value),
        Some(value) => failed(format!("Value {value} outside of range [{}:{}]", range.start(), range.end())),
    }
}

pub fn non_negative_int(tag: &Tag) -> Read<i32> {
    match codec_int(tag) {
        None => failed(NOT_A_NUMBER),
        Some(value) if value >= 0 => Ok(value),
        Some(value) => failed(format!("Value must be non-negative: {value}")),
    }
}

fn non_negative_float(tag: &Tag) -> Read<f32> {
    match tag.float_value() {
        None => failed(NOT_A_NUMBER),
        Some(value) if !value.is_nan() && !value.is_sign_negative() && value <= f32::MAX => Ok(value),
        Some(value) => failed(format!("Value {} outside of range [{}:{}]", float_to_string(value), float_to_string(0.0), float_to_string(f32::MAX))),
    }
}

fn loot_key(tag: &Tag) -> Read<String> {
    match tag {
        Tag::String(text) => identifier::read(text).map_err(|message| (None, format!("Not a valid resource location: {text} {message}"))),
        _ => failed(NOT_A_STRING),
    }
}

pub(super) fn required<T>(entry: &Compound, key: &str, errors: &mut Vec<String>, read: impl Fn(&Tag) -> Read<T>) -> Option<T> {
    let read = match entry.get(key) {
        Some(value) => read(value),
        None => failed(format!("No key {key} in MapLike[{entry}]")),
    };
    read.map_err(|(_, message)| errors.push(message)).ok()
}

fn weighted_key(tag: &Tag) -> Read<(String, i32)> {
    let Tag::Compound(entry) = tag else {
        return failed(format!("Not a map: {tag}"));
    };
    let mut errors = Vec::new();
    let key = required(entry, DATA, &mut errors, loot_key);
    let weight = required(entry, WEIGHT, &mut errors, non_negative_int);
    settled(key.zip(weight), &errors)
}

fn weighted_keys(tag: &Tag) -> Read<Vec<(String, i32)>> {
    let Tag::List(entries) = tag else {
        return failed(format!("Not a list: {tag}"));
    };
    let mut kept = Vec::new();
    let mut errors = Vec::new();
    for entry in entries {
        match weighted_key(entry) {
            Ok(entry) => kept.push(entry),
            Err((_, message)) => errors.push(message),
        }
    }
    settled(Some(kept), &errors)
}

pub(super) fn weighted_entry(data: Tag, weight: i32) -> Tag {
    let mut entry = Compound::new();
    entry.insert(DATA.to_owned(), data);
    entry.insert(WEIGHT.to_owned(), Tag::Int(weight));
    Tag::Compound(entry)
}

impl TrialSpawnerConfig {
    fn decode(tag: &Tag) -> Read<TrialSpawnerConfig> {
        let Tag::Compound(tag) = tag else {
            return failed(format!("Not a map: {tag}"));
        };
        let default = TrialSpawnerConfig::default();
        let mut errors = Vec::new();
        let config = TrialSpawnerConfig {
            spawn_range: optional(tag, SPAWN_RANGE, default.spawn_range, &mut errors, ranged_int(1..=128)),
            total_mobs: optional(tag, TOTAL_MOBS, default.total_mobs, &mut errors, non_negative_float),
            simultaneous_mobs: optional(tag, SIMULTANEOUS_MOBS, default.simultaneous_mobs, &mut errors, non_negative_float),
            total_added: optional(tag, TOTAL_ADDED, default.total_added, &mut errors, non_negative_float),
            simultaneous_added: optional(tag, SIMULTANEOUS_ADDED, default.simultaneous_added, &mut errors, non_negative_float),
            ticks_between_spawn: optional(tag, TICKS_BETWEEN_SPAWN, default.ticks_between_spawn, &mut errors, ranged_int(0..=i32::MAX)),
            spawn_potentials: optional(tag, SPAWN_POTENTIALS, default.spawn_potentials, &mut errors, potentials),
            loot_tables: optional(tag, LOOT_TABLES, default.loot_tables, &mut errors, weighted_keys),
            ominous_drops: optional(tag, OMINOUS_DROPS, default.ominous_drops, &mut errors, loot_key),
        };
        settled(Some(config), &errors)
    }

    fn save(&self) -> Tag {
        let default = TrialSpawnerConfig::default();
        let mut tag = Compound::new();
        if self.spawn_range != default.spawn_range {
            tag.insert(SPAWN_RANGE.to_owned(), Tag::Int(self.spawn_range));
        }
        for (key, value, fallback) in [
            (TOTAL_MOBS, self.total_mobs, default.total_mobs),
            (SIMULTANEOUS_MOBS, self.simultaneous_mobs, default.simultaneous_mobs),
            (TOTAL_ADDED, self.total_added, default.total_added),
            (SIMULTANEOUS_ADDED, self.simultaneous_added, default.simultaneous_added),
        ] {
            if value.to_bits() != fallback.to_bits() {
                tag.insert(key.to_owned(), Tag::Float(value));
            }
        }
        if self.ticks_between_spawn != default.ticks_between_spawn {
            tag.insert(TICKS_BETWEEN_SPAWN.to_owned(), Tag::Int(self.ticks_between_spawn));
        }
        if self.spawn_potentials != default.spawn_potentials {
            tag.insert(SPAWN_POTENTIALS.to_owned(), self.spawn_potentials.clone());
        }
        if self.loot_tables != default.loot_tables {
            let entries = self.loot_tables.iter().map(|(id, weight)| weighted_entry(Tag::String(id.clone()), *weight)).collect();
            tag.insert(LOOT_TABLES.to_owned(), Tag::List(entries));
        }
        if self.ominous_drops != default.ominous_drops {
            tag.insert(OMINOUS_DROPS.to_owned(), Tag::String(self.ominous_drops.clone()));
        }
        Tag::Compound(tag)
    }

    pub fn spawn_range(&self) -> i32 {
        self.spawn_range
    }

    pub fn ticks_between_spawn(&self) -> i32 {
        self.ticks_between_spawn
    }

    pub fn target_total_mobs(&self, additional_players: usize) -> i32 {
        (self.total_mobs + self.total_added * additional_players as f32).floor() as i32
    }

    pub fn target_simultaneous_mobs(&self, additional_players: usize) -> i32 {
        (self.simultaneous_mobs + self.simultaneous_added * additional_players as f32).floor() as i32
    }

    pub fn ominous_drops(&self) -> &str {
        &self.ominous_drops
    }

    pub fn spawn_potentials(&self) -> &Tag {
        &self.spawn_potentials
    }

    pub fn loot_tables(&self) -> &[(String, i32)] {
        &self.loot_tables
    }

    fn with_spawning(&self, entity: &Compound) -> TrialSpawnerConfig {
        let mut data = Compound::new();
        data.insert(ENTITY.to_owned(), Tag::Compound(entity.clone()));
        TrialSpawnerConfig { spawn_potentials: Tag::List(vec![weighted_entry(Tag::Compound(data), 1)]), ..self.clone() }
    }
}

pub fn spawned_entity(kind: &str, data: Option<&Compound>) -> Compound {
    let mut entity = Compound::new();
    entity.insert(ID.to_owned(), Tag::String(kind.to_owned()));
    if let Some(data) = data {
        entity.merge(data);
    }
    entity
}

impl ConfigHolder {
    pub fn decode(tag: &Tag) -> Read<ConfigHolder> {
        let named = match tag {
            Tag::String(id) => identifier::parse(id),
            _ => None,
        };
        match named {
            Some(id) if trial_spawner_config(&id).is_some() => Ok(ConfigHolder::Reference(id)),
            Some(id) => failed(format!("Failed to get element {id} from registry {REGISTRY}")),
            None => TrialSpawnerConfig::decode(tag).map(ConfigHolder::direct).map_err(|(partial, message)| (partial.map(ConfigHolder::direct), message)),
        }
    }

    pub fn save(&self) -> Tag {
        match self {
            ConfigHolder::Reference(id) => Tag::String(id.clone()),
            ConfigHolder::Direct(config) => config.save(),
        }
    }

    pub fn is_default(&self) -> bool {
        *self == ConfigHolder::default()
    }

    fn direct(config: TrialSpawnerConfig) -> ConfigHolder {
        ConfigHolder::Direct(Arc::new(config))
    }

    pub(super) fn value(&self) -> Option<Arc<TrialSpawnerConfig>> {
        thread_local!(static REGISTERED: RefCell<HashMap<String, Option<Arc<TrialSpawnerConfig>>>> = RefCell::default());
        let id = match self {
            ConfigHolder::Direct(config) => return Some(Arc::clone(config)),
            ConfigHolder::Reference(id) => id,
        };
        REGISTERED.with_borrow_mut(|registered| {
            if let Some(known) = registered.get(id) {
                return known.clone();
            }
            let config = trial_spawner_config(id).and_then(|config| TrialSpawnerConfig::decode(&config).ok()).map(Arc::new);
            registered.insert(id.clone(), config.clone());
            config
        })
    }

    pub fn with_spawning(&self, entity: &Compound) -> Option<ConfigHolder> {
        self.value().map(|config| ConfigHolder::direct(config.with_spawning(entity)))
    }
}

