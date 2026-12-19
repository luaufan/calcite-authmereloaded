use std::cmp::Ordering;

use calcite_java::PriorityQueue;
use calcite_world::pos_hash::PosSet;

pub type Pos = [i32; 3];

const KEPT_SPARE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledTick {
    pub kind: u32,
    pub pos: Pos,
    pub trigger: i64,
    pub priority: i32,
    pub sub_tick: i64,
}

impl ScheduledTick {
    pub fn same_tick_order(&self, other: &ScheduledTick) -> Ordering {
        (self.priority, self.sub_tick).cmp(&(other.priority, other.sub_tick))
    }

    fn queue_order(&self, other: &ScheduledTick) -> Ordering {
        self.trigger.cmp(&other.trigger).then_with(|| self.same_tick_order(other))
    }

    pub fn key(&self) -> (u32, Pos) {
        (self.kind, self.pos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedTick {
    pub kind: u32,
    pub pos: Pos,
    pub delay: i32,
    pub priority: i32,
}

#[derive(Clone, Debug)]
pub struct ChunkTicks {
    queue: PriorityQueue<ScheduledTick>,
    saved: Option<Vec<SavedTick>>,
    present: PosSet<(u32, Pos)>,
}

impl Default for ChunkTicks {
    fn default() -> Self {
        ChunkTicks { queue: PriorityQueue::new(ScheduledTick::queue_order), saved: None, present: PosSet::default() }
    }
}

impl ChunkTicks {
    pub fn from_saved(saved: Vec<SavedTick>) -> ChunkTicks {
        let present = saved.iter().map(|tick| (tick.kind, tick.pos)).collect();
        ChunkTicks { saved: Some(saved), present, ..ChunkTicks::default() }
    }

    pub fn peek(&self) -> Option<ScheduledTick> {
        self.queue.peek().copied()
    }

    pub fn poll(&mut self) -> Option<ScheduledTick> {
        let tick = self.queue.poll()?;
        self.present.remove(&tick.key());
        self.trim();
        Some(tick)
    }

    pub fn schedule(&mut self, tick: ScheduledTick) -> bool {
        let added = self.present.insert(tick.key());
        if added {
            self.queue.add(tick);
        }
        added
    }

    pub fn has_scheduled(&self, kind: u32, pos: Pos) -> bool {
        self.present.contains(&(kind, pos))
    }

    pub fn queued(&self) -> &[ScheduledTick] {
        self.queue.as_slice()
    }

    pub fn remove_if(&mut self, mut remove: impl FnMut(Pos) -> bool) {
        let present = &mut self.present;
        self.queue.retain(|tick| {
            let gone = remove(tick.pos);
            if gone {
                present.remove(&tick.key());
            }
            !gone
        });
        self.trim();
    }

    fn trim(&mut self) {
        let capacity = self.present.capacity();
        if capacity > KEPT_SPARE && self.present.len() * 4 < capacity {
            self.present.shrink_to(self.present.len() * 2);
        }
        self.queue.shrink_spare(KEPT_SPARE);
    }

    pub fn pack(&self, game_time: i64) -> Vec<SavedTick> {
        let mut live = self.queue.as_slice().to_vec();
        live.sort_by_key(|tick| tick.sub_tick);
        let live = live.into_iter().map(|tick| SavedTick {
            kind: tick.kind,
            pos: tick.pos,
            delay: tick.trigger.wrapping_sub(game_time) as i32,
            priority: tick.priority,
        });
        self.saved.iter().flatten().copied().chain(live).collect()
    }

    pub fn unpack(&mut self, game_time: i64) -> Option<ScheduledTick> {
        let saved = self.saved.take()?;
        let mut newest_head = None;
        let first = (saved.len() as i64).wrapping_neg();
        for (offset, saved) in (0i64..).zip(saved) {
            let tick = ScheduledTick {
                kind: saved.kind,
                pos: saved.pos,
                trigger: game_time.wrapping_add(i64::from(saved.delay)),
                priority: saved.priority,
                sub_tick: first.wrapping_add(offset),
            };
            self.queue.add(tick);
            if self.peek() == Some(tick) {
                newest_head = Some(tick);
            }
        }
        newest_head
    }
}
