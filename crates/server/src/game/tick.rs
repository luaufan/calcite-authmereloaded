use std::rc::Rc;
use std::sync::atomic::Ordering;
use crate::clock::Moment;

use calcite_protocol::play;

const TICKS_PER_SECOND: i32 = 20;

use super::commands::CommandSource;
use super::{Game, LATENCY_BROADCAST_TICKS, Listener, TIME_SYNC_INTERVAL, send};
use crate::gui::PlayerEntry;

impl Game {
    pub(super) fn tick_server(&mut self) {
        let started = Moment::now();
        let now = self.shared.millis(started);
        self.send_low_disk_warnings();
        if self.paused_while_empty() {
            self.tick_connections(now);
            self.handle_console_inputs();
            return;
        }
        self.tick_count += 1;
        self.shared.tick_rate.tick();
        let runs = self.shared.tick_rate.runs_normally();
        self.apply_poi_changes();
        for id in &self.joined {
            if let Some(peer) = self.peers.get(id) {
                peer.commands.hold();
            }
        }
        self.profiler.push("commandFunctions");
        self.tick_functions();
        self.profiler.pop();
        if runs {
            self.profiler.push("clocks");
            self.tick_clocks();
            self.profiler.pop();
        }
        if self.tick_count.is_multiple_of(TIME_SYNC_INTERVAL) {
            self.force_game_time_synchronization();
        }
        self.profiler.push("levels");
        self.shared.world.update_respawn_data();
        for level in 0..self.shared.world.levels.len() {
            let world = &self.shared.world;
            self.profiler.push_with(|| format!("ServerLevel[{}] {}", world.data.level_name, world.levels[level].name));
            self.profiler.push("tick");
            self.tick_level(level, runs, now);
            self.profiler.pop();
            self.profiler.pop();
        }
        self.profiler.pop_push("connection");
        self.tick_connections(now);
        self.profiler.pop();
        self.handle_console_inputs();
        self.profiler.push("players");
        self.broadcast_latency();
        self.profiler.pop_push("debugSubscribers");
        self.tick_debug_subscribers();
        if self.shared.tick_rate.runs_normally() {
            self.profiler.pop_push("gameTests");
            self.tick_game_tests();
        }
        self.profiler.pop_push("server gui refresh");
        self.tick_gui();
        self.profiler.pop_push("send chunks");
        for id in &self.joined.clone() {
            if let Some(peer) = self.peers.get_mut(id)
                && let Listener::Play(player) = &mut peer.listener
            {
                let (level, uuid) = (player.level_index(), player.uuid());
                let mut sent = Vec::new();
                player.send_chunks(&peer.commands, &mut self.shared, &mut |chunk| sent.push(chunk));
                for chunk in sent {
                    self.debug.chunk_sent(&self.shared.world.levels[level], level, uuid, chunk, &peer.commands);
                }
            }
            if let Some(peer) = self.peers.get(id) {
                peer.commands.release();
            }
        }
        self.profiler.pop();
        if self.open.load(Ordering::Relaxed) == 0 {
            self.shared.session_id = None;
        }
        self.refresh_status();
        self.tick_autosave();
        self.tick_times.record(self.tick_count, started.elapsed().as_nanos() as u64);
    }

    pub(super) fn force_game_time_synchronization(&mut self) {
        self.profiler.push("timeSync");
        let packet = play::set_time(self.shared.world.data.game_time, &[]);
        for (id, _) in self.in_game() {
            send(&self.peers[&id].commands, packet.clone());
        }
        self.profiler.pop();
    }

    fn tick_gui(&mut self) {
        let Some(link) = &self.shared.gui else {
            return;
        };
        link.set_average_tick(self.tick_times.average(self.tick_count));
        if link.lists_players_at(self.gui_ticks) {
            let players = &self.shared.players;
            link.set_players(
                self.in_game()
                    .map(|(_, player)| PlayerEntry { name: player.profile_name().to_owned(), operator: players.op_level(player.profile.id) > 0 })
                    .collect(),
            );
        }
        self.gui_ticks = self.gui_ticks.wrapping_add(1);
    }

    fn paused_while_empty(&mut self) -> bool {
        let seconds = self.shared.properties.pause_when_empty_seconds;
        let threshold = seconds.saturating_mul(TICKS_PER_SECOND);
        if threshold <= 0 {
            return false;
        }
        if self.in_game().next().is_none() && !self.shared.tick_rate.sprinting() {
            self.empty_ticks = self.empty_ticks.saturating_add(1);
        } else {
            self.empty_ticks = 0;
        }
        if self.empty_ticks < threshold {
            return false;
        }
        if self.empty_ticks == threshold {
            crate::log::info(&format!("Server empty for {seconds} seconds, pausing"));
            self.autosave();
        }
        true
    }

    pub(super) fn apply_poi_changes(&mut self) {
        for level in &mut self.shared.world.levels {
            level.apply_poi_changes();
        }
    }

    fn broadcast_latency(&mut self) {
        self.latency_broadcast_in += 1;
        if self.latency_broadcast_in <= LATENCY_BROADCAST_TICKS {
            return;
        }
        self.latency_broadcast_in = 0;
        let entries: Vec<(u128, i32)> = self
            .in_game()
            .map(|(_, player)| (player.profile.id, player.latency()))
            .collect();
        let packet = play::player_info_latency(&entries);
        for (id, _) in self.in_game() {
            send(&self.peers[&id].commands, packet.clone());
        }
    }

    fn handle_console_inputs(&mut self) {
        for line in std::mem::take(&mut self.console_input) {
            let source = CommandSource::console(&self.shared.world);
            self.perform_prefixed_command(Rc::new(source), &line);
        }
    }
}
