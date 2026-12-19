use std::cell::RefCell;

use super::Entities;
use super::box_slots::NO_SLOT;
use super::sections::chunk_of_key;
use crate::physics::Aabb;

const SECTION_SHIFT: i32 = 4;
const CELL_SCALE: f64 = 0.25;
const CELL_EDGE: i32 = 3;
const CELLS: usize = 16;
const INDEXED_MEMBERS: usize = 16;
const WORD_BITS: usize = 64;

#[derive(Default)]
pub struct CellIndex {
    words: usize,
    cells: Vec<u64>,
    always: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Footprint {
    x: [i8; 2],
    z: [i8; 2],
}

impl Footprint {
    pub const NONE: Footprint = Footprint { x: [CELL_EDGE as i8 + 1, -1], z: [CELL_EDGE as i8 + 1, -1] };

    pub fn of(area: &Aabb, section: i64) -> Footprint {
        let (section_x, section_z) = chunk_of_key(section);
        Footprint { x: span(area.min[0], area.max[0], section_x), z: span(area.min[2], area.max[2], section_z) }
    }

    pub fn holds(&self, other: &Footprint) -> bool {
        self.x[0] <= other.x[0] && other.x[1] <= self.x[1] && self.z[0] <= other.z[0] && other.z[1] <= self.z[1]
    }

    fn mask(&self) -> u16 {
        let mut mask = 0;
        for z in self.z[0]..=self.z[1] {
            for x in self.x[0]..=self.x[1] {
                mask |= 1 << (z as i32 * (CELL_EDGE + 1) + x as i32);
            }
        }
        mask
    }
}

fn span(low: f64, high: f64, section: i32) -> [i8; 2] {
    if low.is_nan() || high.is_nan() {
        return [0, CELL_EDGE as i8];
    }
    let origin = f64::from(section << SECTION_SHIFT);
    let cell = |value: f64| (((value - origin) * CELL_SCALE) as i32).clamp(0, CELL_EDGE) as i8;
    [cell(low), cell(high)]
}

impl Entities {
    pub(super) fn each_candidate(&self, (section, group): (i64, u32), (ids, slots): (&[i32], &[u32]), index: &RefCell<Option<CellIndex>>, area: &Aabb, mut see: impl FnMut(usize)) {
        if ids.len() < INDEXED_MEMBERS {
            (0..ids.len()).for_each(see);
            return;
        }
        let mut held = index.borrow_mut();
        let dirty = self.reaches.take_dirty(group);
        let index = match &mut *held {
            Some(index) if dirty == 0 => index,
            Some(index) if dirty != u64::MAX => {
                self.patch_cells(index, section, ids, slots, dirty);
                index
            }
            Some(index) => {
                self.rebuild_cells(index, section, ids, slots);
                index
            }
            None => {
                let mut fresh = CellIndex::default();
                self.rebuild_cells(&mut fresh, section, ids, slots);
                held.insert(fresh)
            }
        };
        let wanted = Footprint::of(area, section).mask();
        for word in 0..index.words {
            let mut bits = index.always[word];
            let mut mask = wanted;
            while mask != 0 {
                let cell = mask.trailing_zeros() as usize;
                bits |= index.cells[cell * index.words + word];
                mask &= mask - 1;
            }
            while bits != 0 {
                see(word * WORD_BITS + bits.trailing_zeros() as usize);
                bits &= bits - 1;
            }
        }
    }

    fn patch_cells(&self, index: &mut CellIndex, section: i64, ids: &[i32], slots: &[u32], mut dirty: u64) {
        let words = index.words;
        while dirty != 0 {
            let position = dirty.trailing_zeros() as usize;
            dirty &= dirty - 1;
            if position >= ids.len() {
                continue;
            }
            let slot = slots[position];
            if slot == NO_SLOT {
                continue;
            }
            let old_fp = self.reaches.footprint(slot);
            let new_fp = match self.reach_of(ids[position], slot) {
                Some(area) => Footprint::of(&area, section),
                None => old_fp,
            };
            if new_fp == old_fp {
                continue;
            }
            let old_mask = old_fp.mask();
            let new_mask = new_fp.mask();
            let bit = 1u64 << position;
            let mut clear = old_mask & !new_mask;
            while clear != 0 {
                let cell = clear.trailing_zeros() as usize;
                index.cells[cell * words] &= !bit;
                clear &= clear - 1;
            }
            let mut set = new_mask & !old_mask;
            while set != 0 {
                let cell = set.trailing_zeros() as usize;
                index.cells[cell * words] |= bit;
                set &= set - 1;
            }
            self.reaches.set_footprint(slot, new_fp);
        }
    }

    fn rebuild_cells(&self, index: &mut CellIndex, section: i64, ids: &[i32], slots: &[u32]) {
        let words = ids.len().div_ceil(WORD_BITS);
        index.words = words;
        index.cells.clear();
        index.cells.resize(CELLS * words, 0);
        index.always.clear();
        index.always.resize(words, 0);
        for (position, (&id, &slot)) in ids.iter().zip(slots).enumerate() {
            let (word, bit) = (position / WORD_BITS, 1 << (position % WORD_BITS));
            if slot == NO_SLOT {
                index.always[word] |= bit;
                continue;
            }
            self.reaches.set_position(slot, position);
            let footprint = match self.reach_of(id, slot) {
                Some(area) => Footprint::of(&area, section),
                None => self.reaches.footprint(slot),
            };
            self.reaches.set_footprint(slot, footprint);
            let mut mask = footprint.mask();
            while mask != 0 {
                let cell = mask.trailing_zeros() as usize;
                index.cells[cell * words + word] |= bit;
                mask &= mask - 1;
            }
        }
    }
}
