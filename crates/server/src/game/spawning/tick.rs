use calcite_data::game_rule_ids::{SPAWN_MOBS, SPAWN_MONSTERS, SPAWN_PATROLS, SPAWN_PHANTOMS};
use calcite_data::{entity_types, mob_categories, mob_category};
use calcite_random::shuffle;
use std::sync::LazyLock;

use super::custom::{CustomRules, CustomWorld, Watcher};
use super::natural::Spawning;
use super::rules::is_thundering;
use super::thunder::ThunderRules;
use super::state::{ChunkPos, Counted, NearPlayers, SpawnPlayer, SpawnState};
use super::tuning::tuning;
use crate::game::Game;
use crate::game::entities::Entities;
use crate::world::{Level, World};

const MISC: &str = "misc";

fn spawning_monsters(world: &World) -> bool {
    world.rules.boolean(SPAWN_MOBS) && world.rules.boolean(SPAWN_MONSTERS)
}

pub fn update_spawning_monsters(world: &mut World) {
    let spawning = spawning_monsters(world);
    for level in &mut world.levels {
        level.spawning_monsters = spawning;
    }
}

pub fn update_mob_spawning_flags(world: &mut World) {
    let spawning = spawning_monsters(world);
    for level in &mut world.levels {
        level.spawn_enemies = spawning;
    }
}

pub fn spawning_categories(state: &SpawnState, spawn_enemies: bool, persistent: bool) -> Vec<usize> {
    mob_categories()
        .iter()
        .enumerate()
        .filter(|(index, category)| {
            category.name != MISC && (spawn_enemies || category.friendly) && (persistent || !category.persistent) && state.can_spawn_global(*index)
        })
        .map(|(index, _)| index)
        .collect()
}

fn counted_category(kind: usize) -> Option<usize> {
    static COUNTED: LazyLock<Vec<Option<usize>>> = LazyLock::new(|| {
        entity_types().iter().map(|kind| mob_category(kind.category).filter(|&category| mob_categories()[category].name != MISC)).collect()
    });
    COUNTED[kind]
}

pub fn counted(entities: &Entities) -> Vec<Counted> {
    entities
        .passing_members(counted_category)
        .map(|member| Counted {
            kind: member.kind,
            category: member.wanted,
            block: member.position.map(|value| value.floor() as i32),
            mob: member.mob,
        })
        .collect()
}

pub fn spawning_chunks(level: &Level, players: &NearPlayers) -> Vec<ChunkPos> {
    players
        .candidates()
        .filter(|&chunk| players.any_close(chunk) && level.chunk_map.is_ticking(chunk))
        .collect()
}

impl Game {
    pub(super) fn custom_watchers(&self, level: usize) -> Vec<Watcher> {
        self.in_game()
            .filter(|(_, player)| player.level_index() == level)
            .map(|(_, player)| Watcher {
                block: player.position().map(|value| value.floor() as i32),
                spectator: player.is_spectator(),
                alive: player.is_alive(),
                rest: player.time_since_rest(),
            })
            .collect()
    }

    pub(in crate::game) fn tick_custom_spawners(&mut self, level: usize) {
        let watchers = self.custom_watchers(level);
        let difficulty = self.shared.difficulty();
        let (world, ids) = self.shared.world_and_ids();
        let rules = CustomRules {
            difficulty,
            spawn_enemies: world.levels[level].spawn_enemies,
            spawn_phantoms: world.rules.boolean(SPAWN_PHANTOMS),
            spawn_patrols: world.rules.boolean(SPAWN_PATROLS),
            clocks: &world.clocks,
        };
        let mut custom = CustomWorld { level: &mut world.levels[level], entities: &mut self.entities[level], watchers: &watchers, ids, rules, spawned: Vec::new() };
        self.custom_spawners.tick(&mut custom);
        for id in custom.spawned {
            self.start_tracking_entity(level, id, None);
        }
        self.tick_siege(level, &watchers);
        self.tick_trader(level);
    }

    pub(in crate::game) fn spawn_players(&self, level: usize) -> Vec<SpawnPlayer> {
        self.in_game()
            .filter(|(_, player)| player.level_index() == level)
            .map(|(connection, player)| SpawnPlayer {
                connection: Some(connection),
                alive: player.is_alive(),
                position: player.position(),
                area: player.bounding_box(&self.shared),
                spectator: player.is_spectator(),
                creative: player.has_infinite_materials(),
            })
            .collect()
    }

    pub(in crate::game) fn tick_spawning(&mut self, level: usize) {
        let players = NearPlayers::new(&self.shared.world.levels[level], &self.spawn_players(level));
        let mut state = SpawnState::new(&self.shared.world.levels[level], &players, counted(&self.entities[level]).into_iter());
        let spawn_mobs = self.shared.world.rules.boolean(SPAWN_MOBS);
        let persistent = self.shared.world.data.game_time % tuning().natural.persistent_period == 0;
        let categories =
            if spawn_mobs { spawning_categories(&state, self.shared.world.levels[level].spawn_enemies, persistent) } else { Vec::new() };
        let mut chunks = spawning_chunks(&self.shared.world.levels[level], &players);
        shuffle(&mut chunks, &mut self.shared.world.levels[level].random);
        let difficulty = self.shared.difficulty();
        let (world, ids) = self.shared.world_and_ids();
        let thunder = ThunderRules { difficulty, spawn_mobs, clocks: &world.clocks };
        let respawn = (world.respawn_level() == level).then_some([world.respawn_data.x, world.respawn_data.y, world.respawn_data.z]);
        let mut spawning = Spawning {
            level: &mut world.levels[level],
            respawn,
            entities: &mut self.entities[level],
            players: &players,
            difficulty,
            clocks: &world.clocks,
            ids,
            spawned: Vec::new(),
        };
        let storm = spawning.level.weather.is_raining() && is_thundering(spawning.level);
        for chunk in chunks {
            let here = &mut *spawning.level;
            here.increment_inhabited_time(chunk);
            if storm && here.chunk_map.in_entity_ticking_range(chunk) {
                spawning.tick_thunder(chunk, &thunder);
            }
            if !categories.is_empty() && spawning.can_spawn_entities_in(chunk) {
                spawning.spawn_for_chunk(&mut state, chunk, &categories);
            }
        }
        let spawned = spawning.spawned;
        for id in spawned {
            self.start_tracking_entity(level, id, None);
        }
    }
}
