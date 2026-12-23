use std::sync::Arc;

use calcite_data::game_rule_ids::{SPAWN_MOBS, SPAWNER_BLOCKS_WORK};
use calcite_protocol::play::pack_position;

use crate::game::Game;
use crate::log;
use crate::world::block_entities::TrialSpawnerConfig;
use crate::world::interaction::block_center;
use crate::world::trial_spawner::{TrialState, has_potentials, names_entity};
use calcite_java::{hash_map_order, uuid_hash};

type Pos = [i32; 3];

const PEACEFUL: u8 = 0;
const SCAN_INTERVAL: i64 = 20;
const FIRST_SPAWN_DELAY: i64 = 40;
const SHUTTER_DELAY: f32 = 40.0;
const EJECTION_INTERVAL: f32 = 30.0;
const MAX_TRACKING_DISTANCE_SQR: i64 = 47 * 47;
const DETECTED_EVENT: i32 = 3013;
const OMINOUS_DETECTED_EVENT: i32 = 3019;

struct Tick {
    pos: Pos,
    ominous: bool,
    state: TrialState,
    config: Arc<TrialSpawnerConfig>,
}

fn distance_sqr(a: Pos, b: Pos) -> i64 {
    (0..3).map(|axis| i64::from(a[axis] - b[axis]).pow(2)).sum()
}

impl Game {
    pub(in crate::game) fn tick_trial_spawner(&mut self, level: usize, pos: Pos) {
        let (state, ominous) = self.shared.world.levels[level].trial_state(pos);
        let Some(spawner) = self.shared.world.levels[level].trial_spawner(pos) else {
            return;
        };
        let config = spawner.active_config(ominous);
        let tracked: Vec<u128> = spawner.current_mobs.iter().copied().filter(|&uuid| self.keeps_trial_mob(level, pos, uuid)).collect();
        let game_time = self.shared.world.levels[level].game_time();
        if let Some(spawner) = self.shared.world.levels[level].trial_spawner_mut(pos)
            && tracked.len() != spawner.current_mobs.len()
        {
            spawner.current_mobs = tracked;
            spawner.next_mob_spawns_at = game_time + i64::from(config.ticks_between_spawn());
        }
        let tick = Tick { pos, ominous, state, config };
        let next = self.next_trial_state(level, &tick);
        if next != state {
            self.shared.world.levels[level].set_trial_state(pos, next);
        }
        self.send_level_events(level);
    }

    fn keeps_trial_mob(&self, level: usize, pos: Pos, uuid: u128) -> bool {
        let store = &self.entities[level];
        store
            .entity_with_uuid(uuid)
            .and_then(|id| store.get(id))
            .is_some_and(|entity| entity.is_alive() && distance_sqr(entity.body.block_position(), pos) <= MAX_TRACKING_DISTANCE_SQR)
    }

    fn trial_spawns_here(&self) -> bool {
        let rules = &self.shared.world.rules;
        rules.boolean(SPAWNER_BLOCKS_WORK) && self.shared.difficulty() != PEACEFUL && rules.boolean(SPAWN_MOBS)
    }

    fn next_trial_state(&mut self, level: usize, tick: &Tick) -> TrialState {
        match tick.state {
            TrialState::Inactive if self.show_trial_mob(level, tick.pos, tick.ominous) => TrialState::WaitingForPlayers,
            TrialState::Inactive => TrialState::Inactive,
            TrialState::WaitingForPlayers | TrialState::Active if !self.trial_spawns_here() => {
                self.with_trial(level, tick.pos, |spawner| spawner.reset_statistics());
                TrialState::WaitingForPlayers
            }
            TrialState::WaitingForPlayers | TrialState::Active if !self.has_trial_mob(level, tick) => TrialState::Inactive,
            TrialState::WaitingForPlayers => {
                self.detect_trial_players(level, tick);
                let detected = self.with_trial(level, tick.pos, |spawner| !spawner.registered_players.is_empty());
                if detected == Some(true) { TrialState::Active } else { TrialState::WaitingForPlayers }
            }
            TrialState::Active => self.tick_active_trial(level, tick),
            TrialState::WaitingForRewardEjection => self.open_trial_shutter(level, tick),
            TrialState::EjectingReward => self.eject_trial_rewards(level, tick),
            TrialState::Cooldown => self.cool_trial_down(level, tick),
        }
    }

    fn with_trial<T>(&mut self, level: usize, pos: Pos, change: impl FnOnce(&mut crate::world::block_entities::TrialSpawner) -> T) -> Option<T> {
        self.shared.world.levels[level].trial_spawner_mut(pos).map(change)
    }

    fn has_trial_mob(&mut self, level: usize, tick: &Tick) -> bool {
        let data = self.shared.world.levels[level].trial_next_spawn_data(tick.pos, tick.ominous);
        data.as_ref().is_some_and(names_entity) || has_potentials(tick.config.spawn_potentials())
    }

    fn tick_active_trial(&mut self, level: usize, tick: &Tick) -> TrialState {
        let detected = self.with_trial(level, tick.pos, |spawner| spawner.registered_players.len()).unwrap_or(0);
        if detected == 0 {
            let [x, y, z] = tick.pos;
            log::error(&format!("Trial Spawner at BlockPos{{x={x}, y={y}, z={z}}} has no detected players"));
        }
        let additional = detected.saturating_sub(1);
        self.detect_trial_players(level, tick);
        if self.shared.world.levels[level].trial_state(tick.pos).1 {
            self.spawn_ominous_item_spawner(level, tick.pos);
        }
        let game_time = self.shared.world.levels[level].game_time();
        let Some(spawner) = self.shared.world.levels[level].trial_spawner(tick.pos) else {
            return tick.state;
        };
        if spawner.total_mobs_spawned >= tick.config.target_total_mobs(additional) {
            if !spawner.current_mobs.is_empty() {
                return tick.state;
            }
            let cooldown = spawner.target_cooldown;
            self.with_trial(level, tick.pos, |spawner| {
                spawner.cooldown_ends_at = game_time + i64::from(cooldown);
                spawner.total_mobs_spawned = 0;
                spawner.next_mob_spawns_at = 0;
            });
            return TrialState::WaitingForRewardEjection;
        }
        let ready = game_time >= spawner.next_mob_spawns_at && (spawner.current_mobs.len() as i32) < tick.config.target_simultaneous_mobs(additional);
        if ready && let Some(uuid) = self.spawn_trial_mob(level, tick.pos, tick.ominous, &tick.config) {
            self.with_trial(level, tick.pos, |spawner| {
                spawner.current_mobs.push(uuid);
                spawner.total_mobs_spawned += 1;
                spawner.next_mob_spawns_at = game_time + i64::from(tick.config.ticks_between_spawn());
            });
            self.shared.world.levels[level].repick_trial_spawn_data(tick.pos, tick.config.spawn_potentials());
        }
        tick.state
    }

    fn trial_players(&self, level: usize, pos: Pos, sight: bool) -> Vec<u128> {
        let here = &self.shared.world.levels[level];
        let Some(spawner) = here.trial_spawner(pos) else {
            return Vec::new();
        };
        let range = f64::from(spawner.player_range);
        let center = block_center(pos);
        self.in_game()
            .filter(|(_, player)| player.level_index() == level && !player.is_creative() && !player.is_spectator())
            .filter(|(_, player)| {
                let block = player.position().map(|axis| axis.floor() as i32);
                (distance_sqr(block, pos) as f64) < range * range
            })
            .filter(|(_, player)| !sight || here.trial_line_of_sight(center, player.eye_position(&self.shared, true)))
            .map(|(_, player)| player.profile.id)
            .collect()
    }

    fn detect_trial_players(&mut self, level: usize, tick: &Tick) {
        let here = &self.shared.world.levels[level];
        let game_time = here.game_time();
        if (pack_position(tick.pos) + game_time) % SCAN_INTERVAL != 0 {
            return;
        }
        let ominous = here.trial_state(tick.pos).1;
        let cooling = tick.state == TrialState::Cooldown;
        if cooling && ominous {
            return;
        }
        let sighted = self.trial_players(level, tick.pos, true);
        let became = !ominous && !sighted.is_empty() && self.turn_trial_ominous(level, tick.pos, &sighted);
        if cooling && !became {
            return;
        }
        let first = self.shared.world.levels[level].trial_spawner(tick.pos).is_some_and(|spawner| spawner.registered_players.is_empty());
        let found = if first { sighted } else { self.trial_players(level, tick.pos, false) };
        let Some(spawner) = self.shared.world.levels[level].trial_spawner_mut(tick.pos) else {
            return;
        };
        let before = spawner.registered_players.len();
        for uuid in found {
            if !spawner.registered_players.contains(&uuid) {
                spawner.registered_players.push(uuid);
            }
        }
        let detected = spawner.registered_players.len();
        if detected == before {
            return;
        }
        spawner.next_mob_spawns_at = spawner.next_mob_spawns_at.max(game_time + FIRST_SPAWN_DELAY);
        if became {
            return;
        }
        let event = if ominous { OMINOUS_DETECTED_EVENT } else { DETECTED_EVENT };
        self.shared.world.levels[level].level_event(event, tick.pos, detected as i32);
    }

    fn open_trial_shutter(&mut self, level: usize, tick: &Tick) -> TrialState {
        let here = &mut self.shared.world.levels[level];
        let game_time = here.game_time();
        let Some(spawner) = here.trial_spawner(tick.pos) else {
            return tick.state;
        };
        let started = spawner.cooldown_ends_at - i64::from(spawner.target_cooldown);
        if (game_time as f32) < started as f32 + SHUTTER_DELAY {
            return tick.state;
        }
        here.trial_shutter(tick.pos, true);
        TrialState::EjectingReward
    }

    fn eject_trial_rewards(&mut self, level: usize, tick: &Tick) -> TrialState {
        let here = &mut self.shared.world.levels[level];
        let game_time = here.game_time();
        let Some(spawner) = here.trial_spawner(tick.pos) else {
            return tick.state;
        };
        let started = spawner.cooldown_ends_at - i64::from(spawner.target_cooldown);
        if (game_time - started) as f32 % EJECTION_INTERVAL != 0.0 {
            return tick.state;
        }
        if spawner.registered_players.is_empty() {
            here.trial_shutter(tick.pos, false);
            self.with_trial(level, tick.pos, |spawner| spawner.ejecting_loot_table = None);
            return TrialState::Cooldown;
        }
        let table = match spawner.ejecting_loot_table.clone() {
            Some(table) => Some(table),
            None => {
                let picked = here.pick_trial_loot(tick.config.loot_tables());
                self.with_trial(level, tick.pos, |spawner| spawner.ejecting_loot_table.clone_from(&picked));
                picked
            }
        };
        if let Some(table) = table {
            self.eject_trial_reward(level, tick.pos, &table);
        }
        self.with_trial(level, tick.pos, |spawner| {
            let hashes: Vec<i32> = spawner.registered_players.iter().map(|&uuid| uuid_hash(uuid)).collect();
            if let Some(&first) = hash_map_order(&hashes).first() {
                spawner.registered_players.remove(first);
            }
        });
        tick.state
    }

    fn cool_trial_down(&mut self, level: usize, tick: &Tick) -> TrialState {
        let pos = tick.pos;
        self.detect_trial_players(level, tick);
        let rejoined = self.with_trial(level, pos, |spawner| {
            let rejoined = !spawner.registered_players.is_empty();
            if rejoined {
                spawner.total_mobs_spawned = 0;
                spawner.next_mob_spawns_at = 0;
            }
            rejoined
        });
        if rejoined == Some(true) {
            return TrialState::Active;
        }
        let here = &mut self.shared.world.levels[level];
        let finished = here.trial_spawner(pos).is_some_and(|spawner| here.game_time() >= spawner.cooldown_ends_at);
        if !finished {
            return TrialState::Cooldown;
        }
        here.clear_trial_ominous(pos);
        if let Some(spawner) = here.trial_spawner_mut(pos) {
            spawner.reset();
        }
        TrialState::WaitingForPlayers
    }
}
