use std::sync::Arc;

use calcite_codec as codec;
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};

use calcite_data::identifier;

use super::spawn_data;
use super::trial_config::{ConfigHolder, TrialSpawnerConfig, combined, non_negative_int, optional, ranged_int};
use super::vault::{long, uuids};

const REGISTERED_PLAYERS: &str = "registered_players";
const CURRENT_MOBS: &str = "current_mobs";
const COOLDOWN_ENDS_AT: &str = "cooldown_ends_at";
const NEXT_MOB_SPAWNS_AT: &str = "next_mob_spawns_at";
const TOTAL_MOBS_SPAWNED: &str = "total_mobs_spawned";
const SPAWN_DATA: &str = "spawn_data";
const EJECTING_LOOT_TABLE: &str = "ejecting_loot_table";
const NORMAL_CONFIG: &str = "normal_config";
const OMINOUS_CONFIG: &str = "ominous_config";
const TARGET_COOLDOWN: &str = "target_cooldown_length";
const PLAYER_RANGE: &str = "required_player_range";
const DEFAULT_COOLDOWN: i32 = 36000;
const DEFAULT_RANGE: i32 = 14;

#[derive(Clone, Debug, PartialEq)]
pub struct TrialSpawner {
    pub registered_players: Vec<u128>,
    pub current_mobs: Vec<u128>,
    pub cooldown_ends_at: i64,
    pub next_mob_spawns_at: i64,
    pub total_mobs_spawned: i32,
    pub spawn_data: Option<Compound>,
    pub ejecting_loot_table: Option<String>,
    pub normal_config: ConfigHolder,
    pub ominous_config: ConfigHolder,
    pub target_cooldown: i32,
    pub player_range: i32,
    pub displayed: bool,
    pub dispensing: Option<Vec<(ItemStack, i32)>>,
}

impl Default for TrialSpawner {
    fn default() -> TrialSpawner {
        TrialSpawner {
            registered_players: Vec::new(),
            current_mobs: Vec::new(),
            cooldown_ends_at: 0,
            next_mob_spawns_at: 0,
            total_mobs_spawned: 0,
            spawn_data: None,
            ejecting_loot_table: None,
            normal_config: ConfigHolder::default(),
            ominous_config: ConfigHolder::default(),
            target_cooldown: DEFAULT_COOLDOWN,
            player_range: DEFAULT_RANGE,
            displayed: false,
            dispensing: None,
        }
    }
}


struct FullConfig {
    normal: ConfigHolder,
    ominous: ConfigHolder,
    target_cooldown: i32,
    player_range: i32,
}

fn full_config(tag: &Compound) -> (FullConfig, Vec<String>) {
    let mut errors = Vec::new();
    let config = FullConfig {
        normal: optional(tag, NORMAL_CONFIG, ConfigHolder::default(), &mut errors, ConfigHolder::decode),
        ominous: optional(tag, OMINOUS_CONFIG, ConfigHolder::default(), &mut errors, ConfigHolder::decode),
        target_cooldown: optional(tag, TARGET_COOLDOWN, DEFAULT_COOLDOWN, &mut errors, non_negative_int),
        player_range: optional(tag, PLAYER_RANGE, DEFAULT_RANGE, &mut errors, ranged_int(1..=128)),
    };
    (config, errors)
}

pub fn config_problem(tag: &Compound) -> Option<String> {
    combined(&full_config(tag).1).map(|message| format!("Failed to decode from map: {message}"))
}

fn loot_table(tag: &Compound) -> Option<String> {
    match tag.get(EJECTING_LOOT_TABLE)? {
        Tag::String(id) => identifier::parse(id),
        _ => None,
    }
}

impl TrialSpawner {
    pub fn load(&self, tag: &Compound) -> TrialSpawner {
        let (config, _) = full_config(tag);
        TrialSpawner {
            registered_players: uuids(tag, REGISTERED_PLAYERS),
            current_mobs: uuids(tag, CURRENT_MOBS),
            cooldown_ends_at: long(tag, COOLDOWN_ENDS_AT),
            next_mob_spawns_at: long(tag, NEXT_MOB_SPAWNS_AT),
            total_mobs_spawned: tag.get(TOTAL_MOBS_SPAWNED).and_then(|value| codec::int(value).into_result().ok()).filter(|value| *value >= 0).unwrap_or(0),
            spawn_data: tag.compound(SPAWN_DATA).and_then(spawn_data),
            ejecting_loot_table: loot_table(tag),
            normal_config: config.normal,
            ominous_config: config.ominous,
            target_cooldown: config.target_cooldown,
            player_range: config.player_range,
            displayed: self.displayed,
            dispensing: self.dispensing.clone(),
        }
    }

    pub fn save(&self, tag: &mut Compound) {
        for (key, listed) in [(REGISTERED_PLAYERS, &self.registered_players), (CURRENT_MOBS, &self.current_mobs)] {
            if !listed.is_empty() {
                tag.insert(key.to_owned(), Tag::List(listed.iter().copied().map(Tag::from_uuid).collect()));
            }
        }
        for (key, value) in [(COOLDOWN_ENDS_AT, self.cooldown_ends_at), (NEXT_MOB_SPAWNS_AT, self.next_mob_spawns_at)] {
            if value != 0 {
                tag.insert(key.to_owned(), Tag::Long(value));
            }
        }
        if self.total_mobs_spawned != 0 {
            tag.insert(TOTAL_MOBS_SPAWNED.to_owned(), Tag::Int(self.total_mobs_spawned));
        }
        if let Some(data) = &self.spawn_data {
            tag.insert(SPAWN_DATA.to_owned(), Tag::Compound(data.clone()));
        }
        if let Some(table) = &self.ejecting_loot_table {
            tag.insert(EJECTING_LOOT_TABLE.to_owned(), Tag::String(table.clone()));
        }
        for (key, config) in [(NORMAL_CONFIG, &self.normal_config), (OMINOUS_CONFIG, &self.ominous_config)] {
            if !config.is_default() {
                tag.insert(key.to_owned(), config.save());
            }
        }
        if self.target_cooldown != DEFAULT_COOLDOWN {
            tag.insert(TARGET_COOLDOWN.to_owned(), Tag::Int(self.target_cooldown));
        }
        if self.player_range != DEFAULT_RANGE {
            tag.insert(PLAYER_RANGE.to_owned(), Tag::Int(self.player_range));
        }
    }

    pub fn update_tag(&self, active: bool) -> Compound {
        let mut tag = Compound::new();
        if active {
            tag.insert(NEXT_MOB_SPAWNS_AT.to_owned(), Tag::Long(self.next_mob_spawns_at));
        }
        if let Some(data) = &self.spawn_data {
            tag.insert(SPAWN_DATA.to_owned(), Tag::Compound(data.clone()));
        }
        tag
    }

    pub fn active_config(&self, ominous: bool) -> Arc<TrialSpawnerConfig> {
        let holder = if ominous { &self.ominous_config } else { &self.normal_config };
        holder.value().unwrap_or_default()
    }

    pub fn override_entity(&mut self, entity: &Compound) -> bool {
        let (Some(normal), Some(ominous)) = (self.normal_config.with_spawning(entity), self.ominous_config.with_spawning(entity)) else {
            return false;
        };
        self.reset();
        self.normal_config = normal;
        self.ominous_config = ominous;
        true
    }

    pub fn reset(&mut self) {
        self.current_mobs.clear();
        self.spawn_data = None;
        self.reset_statistics();
    }

    pub fn reset_statistics(&mut self) {
        self.registered_players.clear();
        self.total_mobs_spawned = 0;
        self.next_mob_spawns_at = 0;
        self.cooldown_ends_at = 0;
    }
}
