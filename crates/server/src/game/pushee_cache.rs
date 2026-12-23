use std::sync::Arc;

use super::Game;
use super::entities::pushing::Pushee;
use crate::messages::ConnectionId;

#[derive(Default)]
pub(super) struct PusheeCache {
    levels: Vec<CachedLevel>,
}

#[derive(Default)]
struct CachedLevel {
    chunk_writes: u64,
    seats: Vec<Seat>,
    pushees: Arc<Vec<Pushee>>,
}

struct Seat {
    connection: ConnectionId,
    stamp: Option<u64>,
    at: Option<usize>,
}

impl Game {
    pub(super) fn cached_player_pushees(&mut self, level: usize) -> Arc<Vec<Pushee>> {
        let mut cache = std::mem::take(&mut self.pushee_cache);
        if cache.levels.len() <= level {
            cache.levels.resize_with(level + 1, CachedLevel::default);
        }
        let cached = &mut cache.levels[level];
        let chunk_writes = self.shared.world.levels[level].chunk_writes();
        self.shared.world.levels[level].chunk_reads.muted(|| {
            if cached.chunk_writes != chunk_writes || !self.refresh_seats(level, cached) {
                *cached = self.seated(level, chunk_writes);
            }
        });
        let pushees = Arc::clone(&cached.pushees);
        self.pushee_cache = cache;
        pushees
    }

    fn seated(&self, level: usize, chunk_writes: u64) -> CachedLevel {
        let mut pushees = Vec::with_capacity(self.joined.len());
        let seats = self
            .joined
            .iter()
            .map(|&connection| {
                let pushee = self.pushee_in(level, connection);
                let at = pushee.is_some().then_some(pushees.len());
                pushees.extend(pushee);
                Seat { connection, stamp: self.peers.stamp(&connection), at }
            })
            .collect();
        CachedLevel { chunk_writes, seats, pushees: Arc::new(pushees) }
    }

    fn refresh_seats(&self, level: usize, cached: &mut CachedLevel) -> bool {
        if cached.seats.len() != self.joined.len() {
            return false;
        }
        let teams = self.scoreboard.team_count() > 0;
        for (seat, &connection) in cached.seats.iter_mut().zip(&self.joined) {
            let stamp = self.peers.stamp(&connection);
            if seat.connection != connection {
                return false;
            }
            if seat.stamp == stamp {
                let Some(at) = seat.at else {
                    continue;
                };
                let known = &cached.pushees[at];
                if !(teams || known.passenger || known.team.is_some()) {
                    continue;
                }
                let Some(player) = self.player(connection) else {
                    return false;
                };
                player.link_pushee(&self.scoreboard, &self.entities[level], &mut Arc::make_mut(&mut cached.pushees)[at]);
                continue;
            }
            match (seat.at, self.pushee_in(level, connection)) {
                (Some(at), Some(pushee)) => Arc::make_mut(&mut cached.pushees)[at] = pushee,
                (None, None) => {}
                _ => return false,
            }
            seat.stamp = stamp;
        }
        true
    }

    fn pushee_in(&self, level: usize, connection: ConnectionId) -> Option<Pushee> {
        let player = self.player(connection).filter(|player| player.level_index() == level)?;
        Some(player.pushee(&self.shared, &self.scoreboard, &self.entities[level]))
    }
}
