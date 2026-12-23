use std::collections::VecDeque;

use calcite_java::{LongKey, OpenHashMap};

use super::ChunkPos;
use crate::world::pos_hash::PosMap;

const NO_COMPUTED_LEVEL: i32 = 255;
const NO_NODE: i64 = pack((1_875_066, 1_875_066));

const fn pack((x, z): ChunkPos) -> i64 {
    (x as u32 as i64) | ((z as u32 as i64) << 32)
}

fn unpack(node: i64) -> ChunkPos {
    (node as i32, (node >> 32) as i32)
}

fn around(node: i64) -> impl Iterator<Item = i64> {
    let (x, z) = unpack(node);
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| pack((x.wrapping_add(dx), z.wrapping_add(dz)))))
}

#[derive(Default)]
struct Queue {
    order: VecDeque<(i64, u64)>,
    queued: PosMap<i64, u64>,
    next: u64,
}

impl Queue {
    fn add(&mut self, node: i64) {
        if self.queued.contains_key(&node) {
            return;
        }
        self.queued.insert(node, self.next);
        self.order.push_back((node, self.next));
        self.next += 1;
    }

    fn remove(&mut self, node: i64) {
        self.queued.remove(&node);
        if self.queued.is_empty() {
            self.order.clear();
        }
    }

    fn remove_first(&mut self) -> i64 {
        loop {
            let (node, stamp) = self.order.pop_front().expect("a queued level holds a node");
            if self.queued.get(&node) == Some(&stamp) {
                self.queued.remove(&node);
                return node;
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.queued.is_empty()
    }
}

pub struct SimulationTracker {
    level_count: i32,
    queues: Vec<Queue>,
    first_queued: usize,
    computed: PosMap<i64, u8>,
    chunks: OpenHashMap<LongKey, u8>,
    changes: u64,
}

type Source<'a> = &'a dyn Fn(ChunkPos) -> i32;

impl SimulationTracker {
    pub fn new(absent: u8) -> SimulationTracker {
        let level_count = usize::from(absent) + 1;
        SimulationTracker {
            level_count: level_count as i32,
            queues: (0..level_count).map(|_| Queue::default()).collect(),
            first_queued: level_count,
            computed: PosMap::default(),
            chunks: OpenHashMap::default(),
            changes: 0,
        }
    }

    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn level(&self, pos: ChunkPos) -> u8 {
        self.stored(pack(pos)) as u8
    }

    pub fn chunks(&self) -> impl Iterator<Item = (ChunkPos, u8)> + '_ {
        self.chunks.iter().map(|(key, &level)| (unpack(key.0), level))
    }

    pub fn update(&mut self, pos: ChunkPos, level_from: i32, only_decreased: bool, source: Source) {
        let node = pack(pos);
        self.check_edge((NO_NODE, node), level_from, (self.stored(node), self.computed_of(node)), only_decreased, source);
    }

    pub fn run_all_updates(&mut self, source: Source) {
        let top = self.top();
        while self.first_queued < self.queues.len() {
            let node = self.remove_first();
            let level = self.stored(node).clamp(0, top);
            let computed = self.computed.remove(&node).map_or(NO_COMPUTED_LEVEL, i32::from);
            if computed < level {
                self.set_level(node, computed);
                self.check_neighbors(node, computed, true, source);
            } else if computed > level {
                self.set_level(node, top);
                if computed != top {
                    self.enqueue(node, self.priority(top, computed));
                    self.computed.insert(node, computed as u8);
                }
                self.check_neighbors(node, level, false, source);
            }
        }
    }

    fn top(&self) -> i32 {
        self.level_count - 1
    }

    fn stored(&self, node: i64) -> i32 {
        self.chunks.get(&LongKey(node)).map_or(self.top(), |&level| i32::from(level))
    }

    fn computed_of(&self, node: i64) -> i32 {
        self.computed.get(&node).map_or(NO_COMPUTED_LEVEL, |&level| i32::from(level))
    }

    fn set_level(&mut self, node: i64, level: i32) {
        self.changes += 1;
        if level >= self.top() {
            self.chunks.remove(&LongKey(node));
        } else {
            self.chunks.insert(LongKey(node), level as u8);
        }
    }

    fn priority(&self, level: i32, computed: i32) -> usize {
        level.min(computed).min(self.top()) as usize
    }

    fn from_neighbor(&self, from: i64, to: i64, from_level: i32, source: Source) -> i32 {
        if from == NO_NODE { source(unpack(to)) } else { from_level + 1 }
    }

    fn computed_level(&self, node: i64, known_parent: i64, known_level: i32, source: Source) -> i32 {
        let mut computed = known_level;
        for neighbor in around(node) {
            let neighbor = if neighbor == node { NO_NODE } else { neighbor };
            if neighbor == known_parent {
                continue;
            }
            computed = computed.min(self.from_neighbor(neighbor, node, self.stored(neighbor), source));
            if computed == 0 {
                return computed;
            }
        }
        computed
    }

    fn check_edge(&mut self, (from, to): (i64, i64), level_from: i32, (level_to, stored_computed): (i32, i32), only_decreased: bool, source: Source) {
        if to == NO_NODE {
            return;
        }
        let top = self.top();
        let level_from = level_from.clamp(0, top);
        let level_to = level_to.clamp(0, top);
        let was_consistent = stored_computed == NO_COMPUTED_LEVEL;
        let old_computed = if was_consistent { level_to } else { stored_computed };
        let new_computed = if only_decreased { old_computed.min(level_from) } else { self.computed_level(to, from, level_from, source).clamp(0, top) };
        let old_priority = self.priority(level_to, old_computed);
        if level_to != new_computed {
            let new_priority = self.priority(level_to, new_computed);
            if old_priority != new_priority && !was_consistent {
                self.dequeue(to, old_priority, new_priority);
            }
            self.enqueue(to, new_priority);
            self.computed.insert(to, new_computed as u8);
        } else if !was_consistent {
            self.dequeue(to, old_priority, self.queues.len());
            self.computed.remove(&to);
        }
    }

    fn check_neighbor(&mut self, from: i64, to: i64, level: i32, only_decreased: bool, source: Source) {
        let top = self.top();
        let stored_computed = self.computed_of(to);
        let level_from = self.from_neighbor(from, to, level, source).clamp(0, top);
        if only_decreased {
            self.check_edge((from, to), level_from, (self.stored(to), stored_computed), true, source);
            return;
        }
        let was_consistent = stored_computed == NO_COMPUTED_LEVEL;
        let old_computed = if was_consistent { self.stored(to).clamp(0, top) } else { stored_computed };
        if level_from == old_computed {
            let level_to = if was_consistent { old_computed } else { self.stored(to) };
            self.check_edge((from, to), top, (level_to, stored_computed), false, source);
        }
    }

    fn check_neighbors(&mut self, node: i64, level: i32, only_decreased: bool, source: Source) {
        if only_decreased && level >= self.level_count - 2 {
            return;
        }
        for neighbor in around(node).filter(|&neighbor| neighbor != node) {
            self.check_neighbor(node, neighbor, level, only_decreased, source);
        }
    }

    fn enqueue(&mut self, node: i64, key: usize) {
        self.queues[key].add(node);
        self.first_queued = self.first_queued.min(key);
    }

    fn dequeue(&mut self, node: i64, key: usize, upper_bound: usize) {
        self.queues[key].remove(node);
        if self.queues[key].is_empty() && self.first_queued == key {
            self.find_first_queued(upper_bound);
        }
    }

    fn remove_first(&mut self) -> i64 {
        let key = self.first_queued;
        let node = self.queues[key].remove_first();
        if self.queues[key].is_empty() {
            self.find_first_queued(self.queues.len());
        }
        node
    }

    fn find_first_queued(&mut self, upper_bound: usize) {
        let old = self.first_queued;
        self.first_queued = (old + 1..upper_bound).find(|&key| !self.queues[key].is_empty()).unwrap_or(upper_bound);
    }
}
