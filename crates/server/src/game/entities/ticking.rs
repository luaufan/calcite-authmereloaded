use super::Entities;
use super::sections::chunk_of_key;
use crate::world::pos_hash::PosMap;

#[derive(Default)]
pub struct TickList {
    slots: Vec<Option<i32>>,
    index: PosMap<i32, usize>,
}

impl TickList {
    fn add(&mut self, id: i32) {
        if self.index.contains_key(&id) {
            return;
        }
        self.index.insert(id, self.slots.len());
        self.slots.push(Some(id));
    }

    fn remove(&mut self, id: i32) {
        let Some(slot) = self.index.remove(&id) else {
            return;
        };
        self.slots[slot] = None;
        if self.index.len() * 2 < self.slots.len() {
            self.slots.retain(Option::is_some);
            for (slot, &id) in self.slots.iter().flatten().enumerate() {
                self.index.insert(id, slot);
            }
        }
    }

    fn contains(&self, id: i32) -> bool {
        self.index.contains_key(&id)
    }

    fn snapshot(&self) -> Vec<i32> {
        self.slots.iter().flatten().copied().collect()
    }
}

impl Entities {
    pub(in crate::game) fn tick_order(&self) -> Vec<i32> {
        self.tick_list.snapshot()
    }

    pub(in crate::game) fn in_tick_list(&self, id: i32) -> bool {
        self.tick_list.contains(id)
    }

    pub(super) fn start_ticking_always(&mut self, id: i32) {
        self.tick_list.add(id);
    }

    pub(super) fn start_ticking_in(&mut self, id: i32, section: i64) {
        if self.ticking_chunks.contains(&chunk_of_key(section)) {
            self.tick_list.add(id);
        }
    }

    pub(super) fn stop_ticking(&mut self, id: i32) {
        self.tick_list.remove(id);
    }

    pub(super) fn follow_section(&mut self, id: i32, from: i64, to: i64) {
        self.note_section_change(id, from, to);
        let was = self.ticking_chunks.contains(&chunk_of_key(from));
        let is = self.ticking_chunks.contains(&chunk_of_key(to));
        if was && !is {
            self.tick_list.remove(id);
        } else if is && !was {
            self.tick_list.add(id);
        }
    }

    pub(in crate::game) fn set_chunk_ticking(&mut self, chunk: (i32, i32), ticking: bool) {
        let mut changed = false;
        self.watching_access(chunk, |store| {
            changed = if ticking { store.ticking_chunks.insert(chunk) } else { store.ticking_chunks.remove(&chunk) };
        });
        if !changed {
            return;
        }
        for id in self.sections.in_chunk(chunk) {
            if self.players.contains_key(&id) {
                continue;
            }
            if ticking {
                self.tick_list.add(id);
            } else {
                self.tick_list.remove(id);
            }
        }
    }
}
