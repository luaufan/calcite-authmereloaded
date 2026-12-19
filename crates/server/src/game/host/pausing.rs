use crate::clock::Moment;
use crate::log;
use crate::messages::ConnectionId;
use crate::world::ChunkSave;

use super::super::play::Scores;
use super::super::{Game, Listener, Peer};

impl Game {
    pub(in crate::game) fn tick(&mut self) {
        let in_game = self.in_game().next().is_some();
        let Some(host) = self.shared.host.as_mut() else {
            self.tick_server();
            return;
        };
        let was_paused = host.paused;
        host.paused = host.client_paused || !in_game;
        let paused = host.paused;
        if !was_paused && paused {
            self.profiler.push("autoSave");
            log::info("Saving and pausing game...");
            self.save_everything(ChunkSave::Autosave, false, false);
            self.profiler.pop();
        }
        if paused {
            self.tick_paused();
        } else {
            if was_paused {
                self.force_game_time_synchronization();
            }
            self.tick_server();
            self.follow_client_distances();
        }
        self.report_host_state();
    }

    fn tick_paused(&mut self) {
        let now = self.shared.millis(Moment::now());
        self.tick_connections(now);
        let players: Vec<ConnectionId> = self.in_game().map(|(id, _)| id).collect();
        for id in players {
            let mut others = Vec::new();
            if let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) {
                let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
                player.award_paused_tick(commands, &mut scores);
            }
            self.broadcast_from(id, &others);
        }
    }
}
