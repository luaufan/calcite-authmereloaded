use super::rules::RULES;
use super::status::ChunkStatus;
use super::{ChunkMap, ChunkPos};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum FullStatus {
    Inaccessible,
    Full,
    BlockTicking,
    EntityTicking,
}

#[derive(Clone, Copy)]
pub struct Statuses {
    pub allowed: FullStatus,
    pub promoted: FullStatus,
}

impl FullStatus {
    pub fn of_level(level: u8) -> FullStatus {
        if RULES.is_entity_ticking(level) {
            FullStatus::EntityTicking
        } else if RULES.is_block_ticking(level) {
            FullStatus::BlockTicking
        } else if RULES.is_full(level) {
            FullStatus::Full
        } else {
            FullStatus::Inaccessible
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stored {
    Unread,
    Reading,
    Saved(ChunkStatus),
    Missing,
}

pub struct Holder {
    pub level: u8,
    pub stored: Stored,
    pub reached: Option<ChunkStatus>,
    pub persisted: Option<ChunkStatus>,
    pub busy: bool,
    pub abandoned: bool,
    pub promoted: FullStatus,
    pub accessible_since_save: bool,
    pub lit: bool,
    pub confirming: Option<FullStatus>,
}

impl Holder {
    pub fn new(level: u8) -> Holder {
        Holder {
            level,
            stored: Stored::Unread,
            reached: None,
            persisted: None,
            busy: false,
            abandoned: false,
            promoted: FullStatus::Inaccessible,
            accessible_since_save: RULES.is_full(level),
            lit: false,
            confirming: None,
        }
    }

    pub fn persisted_at_least(&self, status: ChunkStatus) -> bool {
        self.persisted.is_some_and(|persisted| persisted >= status)
    }

    pub fn reached_at_least(&self, status: ChunkStatus) -> bool {
        self.reached.is_some_and(|reached| reached >= status)
    }

    pub fn is_read(&self) -> bool {
        matches!(self.stored, Stored::Saved(_) | Stored::Missing)
    }
}

impl ChunkMap {
    pub fn was_accessible_since_save(&self, pos: ChunkPos) -> bool {
        self.holders.get(&pos).is_some_and(|holder| holder.accessible_since_save)
    }

    pub fn is_ready_for_saving(&self, pos: ChunkPos) -> bool {
        self.holders.get(&pos).is_some_and(|holder| !holder.busy && holder.promoted >= FullStatus::of_level(holder.level))
    }

    pub fn light_finished(&mut self, pos: ChunkPos) {
        if let Some(holder) = self.holders.get_mut(&pos) {
            holder.lit = true;
            self.dirty.insert(pos);
        }
    }

    pub fn refresh_accessibility(&mut self, pos: ChunkPos) {
        if let Some(holder) = self.holders.get_mut(&pos) {
            holder.accessible_since_save = RULES.is_full(holder.level);
        }
    }

    pub(super) fn refresh(&mut self, dirty: crate::world::pos_hash::PosSet<ChunkPos>) {
        let mut reach: crate::world::pos_hash::PosSet<ChunkPos> = Default::default();
        let mut promotions: Vec<ChunkPos> = dirty.iter().copied().collect();
        promotions.sort_unstable_by_key(|pos| (self.holders.get(pos).map_or(u8::MAX, |holder| holder.level), *pos));
        for pos in promotions {
            if self.refresh_full(pos) {
                reach.extend(around(pos, 2));
            }
        }
        for &pos in &dirty {
            reach.extend(around(pos, 2));
        }
        let mut ticking: Vec<ChunkPos> = reach.into_iter().collect();
        ticking.sort_unstable();
        for pos in ticking {
            self.refresh_ticking(pos);
        }
    }

    fn refresh_full(&mut self, pos: ChunkPos) -> bool {
        let Some(holder) = self.holders.get(&pos) else {
            return false;
        };
        let allowed = RULES.is_full(holder.level);
        let was = holder.promoted >= FullStatus::Full;
        let ready = allowed && (was || self.has_full_range(pos));
        if ready == was {
            return false;
        }
        let holder = self.holders.get_mut(&pos).expect("checked above");
        if holder.promoted >= FullStatus::BlockTicking {
            self.ticking_changes += 1;
        }
        holder.promoted = if ready { FullStatus::Full } else { FullStatus::Inaccessible };
        self.forget_recent(pos);
        if ready {
            self.levelled.push(pos);
            self.confirm(pos, FullStatus::Full);
        }
        if ready {
            self.pending_full.remove(&pos);
            if self.pending_full.is_empty() {
                self.demand_stale = true;
            }
        } else if allowed {
            self.pending_full.insert(pos);
            self.demand_stale = true;
        } else {
            self.demand_stale = true;
        }
        true
    }

    fn has_full_range(&self, pos: ChunkPos) -> bool {
        let Some(center) = self.holders.get(&pos) else {
            return false;
        };
        if !center.reached_at_least(ChunkStatus::Full) || !center.lit {
            return false;
        }
        let needed = RULES.full_dependency(1).unwrap_or(ChunkStatus::Empty);
        around(pos, 1).all(|other| self.holders.get(&other).is_some_and(|holder| holder.reached_at_least(needed)))
    }

    fn refresh_ticking(&mut self, pos: ChunkPos) {
        let Some(holder) = self.holders.get(&pos) else {
            return;
        };
        if holder.promoted < FullStatus::Full {
            return;
        }
        let level = holder.level;
        let was = holder.promoted;
        let mut now = FullStatus::Full;
        if RULES.is_block_ticking(level) && (was >= FullStatus::BlockTicking || self.all_full(pos, 1)) {
            now = FullStatus::BlockTicking;
            if RULES.is_entity_ticking(level) && (was >= FullStatus::EntityTicking || self.all_full(pos, 2)) {
                now = FullStatus::EntityTicking;
            }
        }
        if now == was {
            return;
        }
        self.holders.get_mut(&pos).expect("checked above").promoted = now;
        if (now >= FullStatus::BlockTicking) != (was >= FullStatus::BlockTicking) {
            self.ticking_changes += 1;
        }
        self.forget_recent(pos);
        if now >= FullStatus::BlockTicking && was < FullStatus::BlockTicking {
            self.ready.push(pos);
            self.ticking_reached(pos);
        }
        if now == FullStatus::EntityTicking {
            self.confirm(pos, FullStatus::EntityTicking);
        }
    }

    pub(super) fn all_full(&self, (x, z): ChunkPos, radius: i32) -> bool {
        around((x, z), radius).all(|pos| self.holders.get(&pos).is_some_and(|holder| holder.promoted >= FullStatus::Full))
    }
}

pub fn around((x, z): ChunkPos, radius: i32) -> impl Iterator<Item = ChunkPos> {
    (z - radius..=z + radius).flat_map(move |z| (x - radius..=x + radius).map(move |x| (x, z)))
}
