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
    entries: Vec<Entry>,
}

struct Entry {
    connection: ConnectionId,
    stamp: u64,
    pushee: Pushee,
}

impl Game {
    pub(super) fn cached_player_pushees(&mut self, level: usize) -> Vec<Pushee> {
        let mut cache = std::mem::take(&mut self.pushee_cache);
        if cache.levels.len() <= level {
            cache.levels.resize_with(level + 1, CachedLevel::default);
        }
        let cached = &mut cache.levels[level];
        let chunk_writes = self.shared.world.levels[level].chunk_writes();
        if cached.chunk_writes != chunk_writes {
            cached.entries.clear();
            cached.chunk_writes = chunk_writes;
        }
        let previous = std::mem::take(&mut cached.entries);
        cached.entries = self.refreshed_entries(level, previous);
        let pushees = cached.entries.iter().map(|entry| entry.pushee.clone()).collect();
        self.pushee_cache = cache;
        pushees
    }

    fn refreshed_entries(&self, level: usize, previous: Vec<Entry>) -> Vec<Entry> {
        let store = &self.entities[level];
        self.shared.world.levels[level].chunk_reads.muted(|| {
            self.in_game()
                .filter(|(_, player)| player.level_index() == level)
                .enumerate()
                .map(|(index, (connection, player))| {
                    let stamp = self.peers.stamp(&connection).expect("a player in game has a peer");
                    let kept = previous
                        .get(index)
                        .filter(|entry| entry.connection == connection)
                        .map(|_| index)
                        .or_else(|| previous.iter().position(|entry| entry.connection == connection))
                        .filter(|&found| previous[found].stamp == stamp);
                    let pushee = match kept {
                        Some(found) => {
                            let mut pushee = previous[found].pushee.clone();
                            player.link_pushee(&self.scoreboard, store, &mut pushee);
                            pushee
                        }
                        None => player.pushee(&self.shared, &self.scoreboard, store),
                    };
                    Entry { connection, stamp, pushee }
                })
                .collect()
        })
    }
}
