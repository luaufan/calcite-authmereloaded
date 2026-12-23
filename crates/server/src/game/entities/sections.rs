use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use calcite_java::mth::floor;
use calcite_world::pos_hash::{PosMap, PosSet};

use super::cells::CellIndex;
use super::homes::Homes;
use super::kind_set::KindSet;
use crate::physics::Aabb;

const SECTION_SHIFT: i32 = 4;
const X_BITS: i64 = 0x3F_FFFF;
const Y_BITS: i64 = 0xF_FFFF;
const Z_BITS: i64 = 0x3F_FFFF;
const X_OFFSET: u32 = 42;
const Z_OFFSET: u32 = 20;
const COLUMN_LOOKUPS: i64 = 64;
const DIRECT_LOOKUPS: i64 = 16;

#[derive(Default)]
pub struct Sections {
    members: PosMap<i64, Listed>,
    keys: BTreeSet<i64>,
    groups: u32,
    free_groups: Vec<u32>,
    homes: Homes,
}

#[derive(Default)]
struct Listed {
    ids: Vec<i32>,
    slots: Vec<u32>,
    kinds: Vec<u16>,
    present: KindSet,
    group: u32,
    index: RefCell<Option<CellIndex>>,
}

pub fn section_key(block: [i32; 3]) -> i64 {
    let [x, y, z] = block.map(|value| i64::from(value >> SECTION_SHIFT));
    pack(x, y, z)
}

pub fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(floor)
}

fn pack(x: i64, y: i64, z: i64) -> i64 {
    (x & X_BITS) << X_OFFSET | (y & Y_BITS) | (z & Z_BITS) << Z_OFFSET
}

pub fn chunk_of_key(key: i64) -> (i32, i32) {
    ((key >> X_OFFSET) as i32, unpack_z(key) as i32)
}

fn unpack(key: i64) -> [i64; 3] {
    [key >> X_OFFSET, unpack_y(key), unpack_z(key)]
}

fn unpack_y(key: i64) -> i64 {
    key << 44 >> 44
}

fn unpack_z(key: i64) -> i64 {
    key << 22 >> 42
}

impl Sections {
    pub fn insert(&mut self, key: i64, id: i32, slot: u32, kind: usize) -> (u32, bool) {
        self.homes.settle(kind, key);
        let fresh = !self.members.contains_key(&key);
        let listed = self.members.entry(key).or_insert_with(|| {
            self.keys.insert(key);
            let group = self.free_groups.pop().unwrap_or_else(|| {
                self.groups += 1;
                self.groups - 1
            });
            Listed { group, ..Listed::default() }
        });
        listed.ids.push(id);
        listed.slots.push(slot);
        listed.kinds.push(kind as u16);
        *listed.index.get_mut() = None;
        listed.present.insert(kind);
        (listed.group, fresh)
    }

    pub fn remove(&mut self, key: i64, id: i32) {
        if let Some(listed) = self.members.get_mut(&key) {
            *listed.index.get_mut() = None;
            while let Some(index) = listed.ids.iter().position(|&member| member == id) {
                listed.ids.remove(index);
                listed.slots.remove(index);
                let kind = listed.kinds.remove(index);
                if !listed.kinds.contains(&kind) {
                    listed.present.remove(usize::from(kind));
                }
                self.homes.leave(usize::from(kind), key);
            }
            if listed.ids.is_empty() {
                self.free_groups.push(listed.group);
                self.members.remove(&key);
                self.keys.remove(&key);
            }
        }
    }

    pub fn search_rank(&self, key: i64, id: i32) -> (i64, i64, usize) {
        let index = self.members.get(&key).and_then(|listed| listed.ids.iter().position(|&member| member == id)).unwrap_or(usize::MAX);
        (key >> X_OFFSET, key, index)
    }

    pub fn by_chunk(&self) -> impl Iterator<Item = ((i32, i32), &[i32])> {
        self.keys
            .iter()
            .filter_map(|key| Some((chunk_of_key(*key), self.members.get(key)?.ids.as_slice())))
    }

    pub fn in_chunk(&self, (x, z): (i32, i32)) -> Vec<i32> {
        let (x, z) = (i64::from(x), i64::from(z));
        self.keys
            .range(pack(x, 0, z)..=pack(x, -1, z))
            .filter_map(|key| self.members.get(key))
            .flat_map(|listed| listed.ids.iter().copied())
            .collect()
    }

    pub fn holding(&self, kind: usize) -> PosSet<i64> {
        self.members
            .iter()
            .filter(|(_, listed)| listed.present.contains(kind))
            .map(|(&key, _)| key)
            .collect()
    }

    pub fn reaches_any(area: &Aabb, keys: &PosSet<i64>) -> bool {
        let [x_range, y_range, z_range] = crate::world::entity_reach::section_reach(area);
        x_range.into_iter().any(|x| y_range.clone().any(|y| z_range.clone().any(|z| keys.contains(&pack(x, y, z)))))
    }

    pub fn search(&self, area: &Aabb) -> Vec<i32> {
        let mut found = Vec::new();
        self.visit(area, |_, _, ids, _, _| found.extend_from_slice(ids));
        found
    }

    pub fn visit(&self, area: &Aabb, mut see: impl FnMut(i64, u32, &[i32], &[u32], &RefCell<Option<CellIndex>>)) {
        let [x_range, y_range, z_range] = crate::world::entity_reach::section_reach(area);
        let by_column = z_range.end() - z_range.start() < COLUMN_LOOKUPS;
        self.visit_listed([x_range, y_range, z_range], by_column, |key, listed| see(key, listed.group, &listed.ids, &listed.slots, &listed.index));
    }

    pub fn visit_wanted(&self, area: &Aabb, wanted: &KindSet, mut see: impl FnMut(i64, u32, &[i32], &[u32], &[u16])) {
        let ranges = crate::world::entity_reach::section_reach(area);
        if !self.homes.may_hold(wanted, unpack, &ranges) {
            return;
        }
        let [x_range, y_range, z_range] = ranges;
        let by_column = z_range.end() - z_range.start() < COLUMN_LOOKUPS;
        self.visit_listed([x_range, y_range, z_range], by_column, |key, listed| {
            if !(listed.present & *wanted).is_empty() {
                see(key, listed.group, &listed.ids, &listed.slots, &listed.kinds);
            }
        });
    }

    fn visit_listed(&self, [x_range, y_range, z_range]: [RangeInclusive<i64>; 3], by_column: bool, mut see: impl FnMut(i64, &Listed)) {
        let direct = by_column && (z_range.end() - z_range.start() + 1) * (y_range.end() - y_range.start() + 1) <= DIRECT_LOOKUPS;
        for x in x_range {
            if direct {
                for z in key_order(&z_range) {
                    for y in key_order(&y_range) {
                        let key = pack(x, y, z);
                        if let Some(listed) = self.members.get(&key) {
                            see(key, listed);
                        }
                    }
                }
                continue;
            }
            if by_column {
                for z in key_order(&z_range) {
                    for &key in self.keys.range(pack(x, 0, z)..=pack(x, -1, z)) {
                        if y_range.contains(&unpack_y(key)) && let Some(listed) = self.members.get(&key) {
                            see(key, listed);
                        }
                    }
                }
                continue;
            }
            for &key in self.keys.range(pack(x, 0, 0)..=pack(x, -1, -1)) {
                if y_range.contains(&unpack_y(key)) && z_range.contains(&unpack_z(key)) && let Some(listed) = self.members.get(&key) {
                    see(key, listed);
                }
            }
        }
    }
}

fn key_order(range: &RangeInclusive<i64>) -> impl Iterator<Item = i64> {
    let (low, high) = (*range.start(), *range.end());
    if low < 0 && high >= 0 { (0..=high).chain(low..=-1) } else { (low..=high).chain(1..=0) }
}

#[cfg(test)]
mod tests {
    use super::{Sections, section_key};

    #[test]
    fn column_lookups_visit_in_slice_order() {
        let mut sections = Sections::default();
        let mut id = 0;
        for x in -2..=2 {
            for y in -5..=5 {
                for z in -6..=6 {
                    id += 1;
                    sections.insert(section_key([x << 4, y << 4, z << 4]), id, 0, 0);
                }
            }
        }
        for (x, y, z) in [(-2..=2, -5..=5, -6..=6), (-1..=0, -1..=1, -2..=3), (0..=1, 0..=2, -3..=-1), (1..=1, -5..=-2, 2..=6), (-2..=-2, 3..=5, -6..=0)] {
            let visit = |by_column| {
                let mut seen = Vec::new();
                sections.visit_listed([x.clone(), y.clone(), z.clone()], by_column, |key, listed| seen.push((key, listed.ids.to_vec())));
                seen
            };
            assert_eq!(visit(true), visit(false));
        }
    }
}
