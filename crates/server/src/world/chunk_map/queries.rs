use super::holders::{Holder, around};
use super::{ChunkMap, ChunkPos, ChunkStatus, FullStatus, KINDS, RULES, Readiness, Statuses, Stored};

impl ChunkMap {
    pub fn level(&self, pos: ChunkPos) -> u8 {
        self.holders.get(&pos).map_or(RULES.max_level + 1, |holder| holder.level)
    }

    pub fn read_stored(&mut self, pos: ChunkPos) {
        self.request_read(pos);
    }

    pub fn can_generate(&self) -> bool {
        self.can_generate
    }

    pub fn request_status(&mut self, pos: ChunkPos, status: ChunkStatus) {
        let requested = self.requests.entry(pos).or_insert(status);
        *requested = (*requested).max(status);
        self.demand_stale = true;
        self.dirty.insert(pos);
    }

    pub fn latest_status(&self, pos: ChunkPos) -> Option<ChunkStatus> {
        self.holders.get(&pos).and_then(|holder| holder.reached)
    }

    pub fn reached(&self, pos: ChunkPos, status: ChunkStatus) -> bool {
        self.holders.get(&pos).is_some_and(|holder| holder.reached_at_least(status))
    }

    pub fn is_read(&self, pos: ChunkPos) -> bool {
        self.holders.get(&pos).is_some_and(Holder::is_read)
    }

    pub fn has_active_tickets(&self) -> bool {
        self.players.occupied().next().is_some() || self.tickets.keep_dimension_active(KINDS.player_simulation)
    }

    pub fn full_level_chunks(&self) -> Vec<ChunkPos> {
        self.holders.iter().filter(|(_, holder)| RULES.is_full(holder.level)).map(|(&pos, _)| pos).collect()
    }

    pub fn has_chunk(&self, pos: ChunkPos) -> bool {
        RULES.is_full(self.level(pos))
    }

    pub fn is_full(&self, pos: ChunkPos) -> bool {
        self.promoted(pos) >= FullStatus::Full
    }

    pub fn is_ticking(&self, pos: ChunkPos) -> bool {
        self.promoted(pos) >= FullStatus::BlockTicking
    }

    fn promoted(&self, pos: ChunkPos) -> FullStatus {
        self.holders.get(&pos).map_or(FullStatus::Inaccessible, |holder| holder.promoted)
    }

    pub fn full_status(&self, pos: ChunkPos) -> FullStatus {
        FullStatus::of_level(self.level(pos))
    }

    pub fn recent_statuses(&self, pos: ChunkPos) -> Statuses {
        if let Some((cached, statuses)) = self.recent.get() {
            if cached == pos {
                return statuses;
            }
        }
        let statuses = Statuses { allowed: self.full_status(pos), promoted: self.promoted(pos) };
        self.recent.set(Some((pos, statuses)));
        statuses
    }

    pub fn in_block_ticking_range(&self, pos: ChunkPos) -> bool {
        RULES.is_block_ticking(self.simulation.level(pos))
    }

    pub fn random_ticking_chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.simulation.chunks().filter(|&(pos, level)| RULES.is_entity_ticking(level) && self.is_ticking(pos)).map(|(pos, _)| pos)
    }

    pub fn reached_entity_ticking(&self, pos: ChunkPos) -> bool {
        self.promoted(pos) >= FullStatus::EntityTicking
    }

    pub fn in_entity_ticking_range(&self, pos: ChunkPos) -> bool {
        RULES.is_entity_ticking(self.simulation.level(pos))
    }

    pub fn readiness(&self, pos: ChunkPos) -> Readiness {
        if self.is_full(pos) {
            return Readiness::Ready;
        }
        let Some(center) = self.holders.get(&pos) else {
            return Readiness::Waiting;
        };
        if self.can_generate {
            return Readiness::Waiting;
        }
        let unavailable = |stored: Stored, needed: ChunkStatus| match stored {
            Stored::Missing => true,
            Stored::Saved(status) => status < needed,
            Stored::Unread | Stored::Reading => false,
        };
        let needed = RULES.loading.step_to(ChunkStatus::Full).accumulated.at(1).unwrap_or(ChunkStatus::Empty);
        let missing_neighbour = around(pos, 1)
            .filter(|&other| other != pos)
            .any(|other| self.holders.get(&other).is_some_and(|holder| unavailable(holder.stored, needed)));
        if unavailable(center.stored, ChunkStatus::Full) || missing_neighbour {
            Readiness::Unavailable
        } else {
            Readiness::Waiting
        }
    }

    pub fn range_readiness(&self, center: ChunkPos, radius: i32) -> Readiness {
        around(center, radius)
            .map(|pos| self.readiness(pos))
            .fold(Readiness::Ready, |all, one| match (all, one) {
                (Readiness::Unavailable, _) | (_, Readiness::Unavailable) => Readiness::Unavailable,
                (Readiness::Waiting, _) | (_, Readiness::Waiting) => Readiness::Waiting,
                _ => Readiness::Ready,
            })
    }
}
