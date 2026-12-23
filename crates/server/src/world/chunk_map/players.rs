use std::collections::HashMap;

use calcite_java::LongOpenHashSet;

use super::ChunkPos;
use super::rules::{KINDS, RULES};
use super::throttle::Throttled;
use super::tickets::Ticket;

pub type PlayerId = u64;

const TRACKED_DISTANCE: i32 = 32;
const AREA_SIDE: usize = 2 * TRACKED_DISTANCE as usize + 1;
const UNTRACKED_LEVEL: u8 = TRACKED_DISTANCE as u8 + 2;

pub enum TicketChange {
    Add(ChunkPos, Ticket),
    Remove(ChunkPos, Ticket),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Present {
    chunk: ChunkPos,
    ignored: bool,
}

pub struct PlayerTickets {
    players: HashMap<PlayerId, Present>,
    per_chunk: crate::world::pos_hash::PosMap<ChunkPos, u32>,
    flushed: Vec<ChunkPos>,
    touched: Vec<ChunkPos>,
    to_update: LongOpenHashSet,
    view_distance: i32,
    simulation_distance: i32,
}

impl PlayerTickets {
    pub fn new(view_distance: i32, simulation_distance: i32) -> PlayerTickets {
        PlayerTickets {
            players: HashMap::new(),
            per_chunk: Default::default(),
            flushed: Vec::new(),
            touched: Vec::new(),
            to_update: LongOpenHashSet::default(),
            view_distance: RULES.clamp_view_distance(view_distance),
            simulation_distance,
        }
    }

    pub fn add(&mut self, id: PlayerId, chunk: ChunkPos, ignored: bool, out: &mut Vec<TicketChange>) {
        self.players.insert(id, Present { chunk, ignored });
        if !ignored {
            self.occupy(chunk, out);
        }
    }

    pub fn moved(&mut self, id: PlayerId, chunk: ChunkPos, ignored: bool, out: &mut Vec<TicketChange>) {
        let next = Present { chunk, ignored };
        let previous = self.players.insert(id, next);
        if previous == Some(next) {
            return;
        }
        if let Some(previous) = previous
            && !previous.ignored
        {
            self.vacate(previous.chunk, out);
        }
        if !ignored {
            self.occupy(chunk, out);
        }
    }

    pub fn remove(&mut self, id: PlayerId, out: &mut Vec<TicketChange>) {
        if let Some(previous) = self.players.remove(&id)
            && !previous.ignored
        {
            self.vacate(previous.chunk, out);
        }
    }

    pub fn occupies(&self, chunk: ChunkPos) -> bool {
        self.per_chunk.contains_key(&chunk)
    }

    pub fn occupied(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.per_chunk.keys().copied()
    }

    pub fn loading_ticket() -> Ticket {
        Ticket::new(KINDS.player_loading, RULES.levels.entity_ticking)
    }

    pub fn view_distance(&self) -> i32 {
        self.view_distance
    }

    pub fn sees(&self, pos: ChunkPos) -> bool {
        i32::from(tracked_level(&self.flushed, pos)) <= self.view_distance
    }

    pub fn flush(&mut self) -> Vec<Throttled> {
        if self.touched.is_empty() {
            return Vec::new();
        }
        let now: Vec<ChunkPos> = self.per_chunk.keys().copied().collect();
        let areas: Vec<[TrackedArea; 2]> = std::mem::take(&mut self.touched).into_iter().map(|centre| [TrackedArea::around(centre, &self.flushed), TrackedArea::around(centre, &now)]).collect();
        for [before, after] in &areas {
            for ((pos, old), new) in square(before.centre, TRACKED_DISTANCE).zip(&before.levels).zip(&after.levels) {
                if old != new {
                    self.to_update.insert(pack(pos));
                }
            }
        }
        let mut events = Vec::new();
        for pos in self.to_update.iter().map(unpack) {
            let Some((old, new)) = areas.iter().find_map(|[before, after]| Some((before.level(pos)?, after.level(pos)?))) else {
                continue;
            };
            events.push(Throttled::Moved(pos, new));
            let (saw, sees) = (i32::from(old) <= self.view_distance, i32::from(new) <= self.view_distance);
            match (saw, sees) {
                (false, true) => events.push(Throttled::Submitted(pos, new)),
                (true, false) => events.push(Throttled::Released(pos)),
                _ => {}
            }
        }
        self.to_update.clear();
        self.flushed = now;
        events
    }

    pub fn set_view_distance(&mut self, distance: i32) -> Vec<Throttled> {
        let mut tracked = LongOpenHashSet::default();
        for &centre in &self.flushed {
            for pos in square(centre, TRACKED_DISTANCE) {
                tracked.insert(pack(pos));
            }
        }
        let mut events = Vec::new();
        for pos in tracked.iter().map(unpack) {
            let level = tracked_level(&self.flushed, pos);
            match (i32::from(level) <= self.view_distance, i32::from(level) <= distance) {
                (false, true) => events.push(Throttled::Submitted(pos, level)),
                (true, false) => events.push(Throttled::Released(pos)),
                _ => {}
            }
        }
        self.view_distance = distance;
        events
    }

    pub fn set_simulation_distance(&mut self, distance: i32) -> Option<[Ticket; 2]> {
        if distance == self.simulation_distance {
            return None;
        }
        let old = self.simulation_ticket();
        self.simulation_distance = distance;
        Some([old, self.simulation_ticket()])
    }

    fn simulation_ticket(&self) -> Ticket {
        let level = (i32::from(RULES.levels.entity_ticking) - self.simulation_distance).max(0);
        Ticket::new(KINDS.player_simulation, level as u8)
    }

    fn occupy(&mut self, chunk: ChunkPos, out: &mut Vec<TicketChange>) {
        let count = self.per_chunk.entry(chunk).or_insert(0);
        *count += 1;
        if *count > 1 {
            return;
        }
        out.push(TicketChange::Add(chunk, self.simulation_ticket()));
        self.touched.push(chunk);
    }

    fn vacate(&mut self, chunk: ChunkPos, out: &mut Vec<TicketChange>) {
        let Some(count) = self.per_chunk.get_mut(&chunk) else {
            return;
        };
        *count -= 1;
        if *count > 0 {
            return;
        }
        self.per_chunk.remove(&chunk);
        out.push(TicketChange::Remove(chunk, self.simulation_ticket()));
        self.touched.push(chunk);
    }
}

struct TrackedArea {
    centre: ChunkPos,
    levels: Vec<u8>,
}

impl TrackedArea {
    fn around(centre: ChunkPos, occupied: &[ChunkPos]) -> TrackedArea {
        let mut levels = vec![u8::MAX; AREA_SIDE * AREA_SIDE];
        for (x, z) in occupied.iter().map(|&(x, z)| (x - centre.0, z - centre.1)).filter(|(x, z)| x.abs().max(z.abs()) <= 2 * TRACKED_DISTANCE) {
            let across: [u8; AREA_SIDE] = std::array::from_fn(|column| (z + TRACKED_DISTANCE - column as i32).unsigned_abs() as u8);
            for (row, line) in levels.as_chunks_mut::<AREA_SIDE>().0.iter_mut().enumerate() {
                let along = (x + TRACKED_DISTANCE - row as i32).unsigned_abs() as u8;
                for (level, &across) in line.iter_mut().zip(&across) {
                    *level = (*level).min(across.max(along));
                }
            }
        }
        for level in levels.iter_mut().filter(|level| i32::from(**level) > TRACKED_DISTANCE) {
            *level = UNTRACKED_LEVEL;
        }
        TrackedArea { centre, levels }
    }

    fn level(&self, (x, z): ChunkPos) -> Option<u8> {
        let within = |axis: i32, centre: i32| usize::try_from(axis - centre + TRACKED_DISTANCE).ok().filter(|&offset| offset < AREA_SIDE);
        Some(self.levels[within(x, self.centre.0)? * AREA_SIDE + within(z, self.centre.1)?])
    }
}

fn tracked_level(occupied: &[ChunkPos], (x, z): ChunkPos) -> u8 {
    occupied
        .iter()
        .map(|&(ox, oz)| (ox - x).abs().max((oz - z).abs()))
        .min()
        .filter(|&distance| distance <= TRACKED_DISTANCE)
        .map_or(UNTRACKED_LEVEL, |distance| distance as u8)
}

fn pack((x, z): ChunkPos) -> i64 {
    (i64::from(x) & 0xFFFF_FFFF) | (i64::from(z) << 32)
}

fn unpack(key: i64) -> ChunkPos {
    (key as i32, (key >> 32) as i32)
}

fn square((x, z): ChunkPos, radius: i32) -> impl Iterator<Item = ChunkPos> {
    (x - radius..=x + radius).flat_map(move |x| (z - radius..=z + radius).map(move |z| (x, z)))
}

#[cfg(test)]
mod tests {
    use super::{TRACKED_DISTANCE, TrackedArea, square, tracked_level};

    #[test]
    fn an_area_holds_the_level_of_each_of_its_chunks() {
        let occupied = [(0, 0), (-40, 12), (33, -61), (64, 64), (65, 0), (-900, 4)];
        for centre in [(0, 0), (1, 0), (-33, 31), (500, 500)] {
            let area = TrackedArea::around(centre, &occupied);
            for (pos, &level) in square(centre, TRACKED_DISTANCE).zip(&area.levels) {
                assert_eq!(level, tracked_level(&occupied, pos), "{pos:?} around {centre:?}");
                assert_eq!(area.level(pos), Some(level));
            }
            assert_eq!(area.level((centre.0 + TRACKED_DISTANCE + 1, centre.1)), None);
        }
    }
}
