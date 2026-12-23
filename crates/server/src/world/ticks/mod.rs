mod container;

use std::collections::VecDeque;

use calcite_java::{LongKey, OpenHashMap, PriorityQueue};
use calcite_world::pos_hash::{PosMap, PosSet};

pub use container::{ChunkTicks, Pos, SavedTick, ScheduledTick};

pub const MAX_TICKS_PER_TICK: usize = 65536;

pub fn chunk_key(x: i32, z: i32) -> i64 {
    (i64::from(x) & 0xffff_ffff) | ((i64::from(z) & 0xffff_ffff) << 32)
}

pub fn unpack_key(key: i64) -> (i32, i32) {
    (key as i32, (key >> 32) as i32)
}

fn chunk_of(pos: Pos) -> i64 {
    chunk_key(pos[0] >> 4, pos[2] >> 4)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Due {
    head: ScheduledTick,
    chunk: i64,
}

impl Due {
    fn order(&self, other: &Due) -> std::cmp::Ordering {
        self.head.same_tick_order(&other.head)
    }
}

struct Area {
    min: Pos,
    max: Pos,
}

impl Area {
    fn contains(&self, pos: Pos) -> bool {
        (0..3).all(|axis| (self.min[axis]..=self.max[axis]).contains(&pos[axis]))
    }

    fn chunks(&self) -> impl Iterator<Item = i64> {
        let (min, max) = (self.min, self.max);
        (min[0] >> 4..=max[0] >> 4).flat_map(move |x| (min[2] >> 4..=max[2] >> 4).map(move |z| chunk_key(x, z)))
    }
}

pub struct LevelTicks {
    containers: PosMap<i64, ChunkTicks>,
    next_trigger: OpenHashMap<LongKey, i64>,
    due: PriorityQueue<Due>,
    this_tick: VecDeque<ScheduledTick>,
    this_tick_keys: PosSet<(u32, Pos)>,
    ran: Vec<ScheduledTick>,
}

impl Default for LevelTicks {
    fn default() -> Self {
        LevelTicks {
            containers: PosMap::default(),
            next_trigger: OpenHashMap::default(),
            due: PriorityQueue::new(Due::order),
            this_tick: VecDeque::new(),
            this_tick_keys: PosSet::default(),
            ran: Vec::new(),
        }
    }
}

impl LevelTicks {
    pub fn add_chunk(&mut self, x: i32, z: i32, ticks: ChunkTicks) {
        let chunk = chunk_key(x, z);
        if let Some(head) = ticks.peek() {
            self.next_trigger.insert(LongKey(chunk), head.trigger);
        }
        self.containers.insert(chunk, ticks);
    }

    pub fn remove_chunk(&mut self, x: i32, z: i32) {
        let chunk = chunk_key(x, z);
        self.containers.remove(&chunk);
        self.next_trigger.remove(&LongKey(chunk));
    }

    pub fn chunk(&self, x: i32, z: i32) -> Option<&ChunkTicks> {
        self.containers.get(&chunk_key(x, z))
    }

    pub fn has_scheduled(&self, kind: u32, pos: Pos) -> bool {
        self.containers.get(&chunk_of(pos)).is_some_and(|ticks| ticks.has_scheduled(kind, pos))
    }

    pub fn will_tick_this_tick(&mut self, kind: u32, pos: Pos) -> bool {
        if self.this_tick_keys.is_empty() {
            self.this_tick_keys.extend(self.this_tick.iter().map(ScheduledTick::key));
        }
        self.this_tick_keys.contains(&(kind, pos))
    }

    pub fn may_run(&self, now: i64) -> bool {
        !self.this_tick.is_empty() || self.next_trigger.values().any(|&trigger| trigger <= now)
    }

    pub fn unpack_chunk(&mut self, x: i32, z: i32, game_time: i64) {
        let chunk = chunk_key(x, z);
        if let Some(head) = self.containers.get_mut(&chunk).and_then(|ticks| ticks.unpack(game_time)) {
            self.next_trigger.insert(LongKey(chunk), head.trigger);
        }
    }

    pub fn schedule(&mut self, tick: ScheduledTick) -> bool {
        let chunk = chunk_of(tick.pos);
        let Some(ticks) = self.containers.get_mut(&chunk) else { return false };
        if !ticks.schedule(tick) {
            return false;
        }
        if ticks.peek() == Some(tick) {
            self.next_trigger.insert(LongKey(chunk), tick.trigger);
        }
        true
    }

    pub fn collect(&mut self, now: i64, limit: usize, mut can_tick: impl FnMut(i64) -> bool) {
        let containers = &self.containers;
        let due = &mut self.due;
        self.next_trigger.retain(|&LongKey(chunk), trigger| {
            if *trigger > now {
                return true;
            }
            let Some(head) = containers.get(&chunk).and_then(ChunkTicks::peek) else { return false };
            if head.trigger > now {
                *trigger = head.trigger;
                return true;
            }
            if !can_tick(chunk) {
                return true;
            }
            due.add(Due { head, chunk });
            false
        });
        self.take_due(now, limit);
        for left in self.due.as_slice() {
            self.next_trigger.insert(LongKey(left.chunk), left.head.trigger);
        }
        self.due.clear();
    }

    fn take_due(&mut self, now: i64, limit: usize) {
        while self.this_tick.len() < limit {
            let Some(Due { chunk, .. }) = self.due.poll() else { break };
            let rival = self.due.peek().map(|other| other.head);
            let ticks = self.containers.get_mut(&chunk).expect("a due chunk is loaded");
            self.this_tick.extend(ticks.poll());
            while self.this_tick.len() < limit {
                let Some(next) = ticks.peek() else { break };
                if next.trigger > now || rival.is_some_and(|rival| next.same_tick_order(&rival).is_gt()) {
                    break;
                }
                self.this_tick.extend(ticks.poll());
            }
            let Some(head) = ticks.peek() else { continue };
            if head.trigger <= now && self.this_tick.len() < limit {
                self.due.add(Due { head, chunk });
            } else {
                self.next_trigger.insert(LongKey(chunk), head.trigger);
            }
        }
    }

    pub fn upcoming(&self) -> Option<&ScheduledTick> {
        self.this_tick.front()
    }

    pub fn next(&mut self) -> Option<ScheduledTick> {
        let tick = self.this_tick.pop_front()?;
        if !self.this_tick_keys.is_empty() {
            self.this_tick_keys.remove(&tick.key());
        }
        self.ran.push(tick);
        Some(tick)
    }

    pub fn finish(&mut self) {
        self.this_tick.clear();
        self.this_tick_keys.clear();
        self.ran.clear();
    }

    pub fn area_ticks(&self, min: Pos, max: Pos) -> Vec<ScheduledTick> {
        let area = Area { min, max };
        let queued = area.chunks().filter_map(|chunk| self.containers.get(&chunk)).flat_map(ChunkTicks::queued);
        self.ran.iter().chain(&self.this_tick).chain(queued).copied().filter(|tick| area.contains(tick.pos)).collect()
    }

    pub fn clear_area(&mut self, min: Pos, max: Pos) {
        let area = Area { min, max };
        for chunk in area.chunks() {
            let Some(ticks) = self.containers.get_mut(&chunk) else { continue };
            let before = ticks.peek();
            ticks.remove_if(|pos| area.contains(pos));
            let after = ticks.peek();
            if after == before {
                continue;
            }
            match after {
                Some(head) => self.next_trigger.insert(LongKey(chunk), head.trigger),
                None => self.next_trigger.remove(&LongKey(chunk)),
            };
        }
        self.ran.retain(|tick| !area.contains(tick.pos));
        self.this_tick.retain(|tick| !area.contains(tick.pos));
    }

    pub fn schedule_copies(&mut self, ticks: Vec<ScheduledTick>, offset: Pos) {
        let Some(lowest) = ticks.iter().map(|tick| tick.sub_tick).min() else { return };
        let highest = ticks.iter().map(|tick| tick.sub_tick).max().unwrap_or(lowest);
        for tick in ticks {
            self.schedule(ScheduledTick {
                pos: [0, 1, 2].map(|axis| tick.pos[axis].wrapping_add(offset[axis])),
                sub_tick: tick.sub_tick.wrapping_sub(lowest).wrapping_add(highest).wrapping_add(1),
                ..tick
            });
        }
    }
}
