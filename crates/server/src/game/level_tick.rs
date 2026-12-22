use super::entities::{boat, mob};
use super::play::{Attackers, Broadcast, Culprit, Scores, StoreFacts};
use super::commands::selector::PLAYER_TYPE;
use super::{Game, Listener};
use crate::messages::ConnectionId;

const TIME_KEEPING_LEVEL: usize = 0;
const EMPTY_TIME_LIMIT: i32 = 300;

impl Game {
    pub(super) fn tick_level(&mut self, level: usize, runs: bool, now: u64) {
        self.shared.world.levels[level].handling_tick = true;
        let world = &self.shared.world;
        world.levels[level].invalidate_attributes(&world.clocks);
        world.levels[level].note_hazard(world.difficulty, &world.clocks);
        if runs {
            self.profiler.push("world border");
            self.shared.world.levels[level].border.tick();
            self.profiler.pop_push("weather");
            self.advance_weather_cycle(level);
            self.profiler.pop();
        }
        self.skip_night(level);
        self.shared.world.levels[level].update_sky_brightness();
        self.profiler.push("tickPending");
        if runs {
            self.tick_pending(level);
        }
        self.recompute_reshaped_paths(level);
        self.profiler.pop_push("raid");
        if runs {
            self.tick_raids(level);
        }
        self.profiler.pop_push("chunkSource");
        self.chunks_ticked = true;
        self.profiler.push("purge");
        self.tick_chunk_source(level, runs);
        self.profiler.pop_push("chunks");
        self.profiler.push("pollingChunks");
        if runs {
            self.profiler.push("tickingChunks");
            self.tick_random_ticks(level);
            self.profiler.pop();
        }
        self.recompute_reshaped_paths(level);
        self.profiler.push("broadcast");
        self.broadcast_light_changes(level);
        self.broadcast_block_changes(level);
        self.profiler.pop();
        self.profiler.pop();
        self.tick_tracking(level);
        self.profiler.pop_push("unload");
        if !self.no_save {
            let dropped = self.shared.world.process_unloads(level);
            self.debug.chunks_dropped(level, &dropped);
            self.shared.world.save_chunks_eagerly(level, now);
        }
        self.profiler.pop();
        self.profiler.pop_push("blockEvents");
        if runs {
            self.run_block_events(level);
        }
        self.shared.world.levels[level].handling_tick = false;
        self.profiler.pop();
        if self.count_empty_time(level, runs) {
            self.profiler.push("entities");
            if runs && self.fight_mut(level).is_some() {
                self.profiler.push("dragonFight");
                self.tick_dragon_fight(level);
                self.profiler.pop();
            }
            self.tick_entities(level, runs);
            self.profiler.pop_push("blockEntities");
            self.refresh_stale_vibrations(level);
            self.tick_block_entities(level, runs);
            self.profiler.pop();
        }
        self.recompute_reshaped_paths(level);
        self.shared.world.levels[level].load_missed_starts();
        self.profiler.push("entityManagement");
        self.manage_entities(level);
        self.profiler.pop_push("entityTracking");
        self.send_entity_changes(level);
        self.profiler.pop();
        self.profiler.push("debugSynchronizers");
        self.tick_debug_values(level);
        self.profiler.pop();
    }

    fn tick_pending(&mut self, level: usize) {
        if level == TIME_KEEPING_LEVEL {
            self.shared.world.data.game_time += 1;
            self.tick_scheduled();
        }
        self.prepare_container_users(level);
        self.prepare_tick_occupants(level);
        self.tick_block_ticks(level);
        self.settle_cart_reads(level);
        self.send_container_sounds(level);
        self.tick_fluid_ticks(level);
    }

    fn count_empty_time(&mut self, level: usize, runs: bool) -> bool {
        let level = &mut self.shared.world.levels[level];
        if level.chunk_map.has_active_tickets() {
            level.empty_time = 0;
        }
        if runs {
            level.empty_time += 1;
        }
        level.empty_time < EMPTY_TIME_LIMIT
    }

    pub(super) fn tick_listed_player(&mut self, level: usize, id: ConnectionId) {
        let Some(player) = self.player(id).filter(|player| !player.is_removed() && player.level_index() == level) else {
            return;
        };
        if let Some(vehicle) = player.vehicle() {
            if self.entities[level].carries(vehicle, player.entity_id()) {
                return;
            }
            self.stop_player_riding(id);
        }
        self.profiler.push("tick");
        self.profiler.push(PLAYER_TYPE);
        self.profiler.count("tickNonPassenger");
        let packets = self.tick_player_entity(id);
        self.announce(id, &packets);
        self.profiler.pop();
        self.profiler.pop();
    }

    pub(super) fn tick_player_entity(&mut self, id: ConnectionId) -> Vec<Broadcast> {
        self.sync_vehicle_movement(id);
        self.tick_game_mode(id);
        let cover = self.player(id).and_then(|player| self.entities[player.level_index()].get(player.vehicle()?)).and_then(boat::passenger_cover);
        if let Some(player) = self.player_mut(id) {
            player.set_vehicle_cover(cover);
        }
        let mut others = Vec::new();
        let mut followups = Vec::new();
        let mut packets = Vec::new();
        let store_facts = self.store_facts(id, None, false);
        let trader = self.refresh_viewed_trader(id);
        let vehicle_in_lava = self.player(id).and_then(|player| self.entities[player.level_index()].get(player.vehicle()?)).is_some_and(|vehicle| vehicle.in_lava());
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.set_store_facts(store_facts);
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: &mut others,
            };
            player.begin_entity_tick(&peer.commands, &mut self.shared, &mut scores, &mut packets, &mut followups);
        }
        self.sync_viewed_trader(id, trader);
        self.follow_camera(id);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: &mut others,
            };
            player.tick_entity(&peer.commands, &mut self.shared, &mut scores, &mut packets, vehicle_in_lava);
            player.set_store_facts(StoreFacts::default());
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
        for followup in followups {
            self.follow_up(id, followup);
        }
        packets
    }

    pub(super) fn attackers(&self, id: ConnectionId) -> Attackers {
        let Some(player) = self.player(id) else {
            return Attackers::default();
        };
        Attackers {
            mob: player.last_attacker().and_then(|uuid| self.found_attacker(uuid)),
            player: player.last_player_attacker().and_then(|uuid| self.found_attacker(uuid)).map(|(culprit, _)| culprit).filter(|culprit| culprit.player),
            tracked: player.tracked_attackers().into_iter().filter_map(|uuid| self.found_attacker(uuid)).map(|(culprit, _)| culprit).collect(),
        }
    }

    pub(in crate::game) fn found_attacker(&self, uuid: u128) -> Option<(Culprit, bool)> {
        if let Some((_, attacker)) = self.in_game().find(|(_, other)| other.uuid() == uuid && !other.is_removed()) {
            return Some((attacker.culprit(&self.scoreboard).aimed(attacker.aim(&self.shared)), attacker.is_alive()));
        }
        self.entities.iter().enumerate().find_map(|(level, store)| {
            let id = store.entity_with_uuid(uuid)?;
            let attacker = store.get(id)?;
            let alive = mob::state(attacker).is_none_or(|_| mob::health(&attacker.data) > 0.0);
            Some((self.mob_culprit(level, id)?, alive))
        })
    }
}
