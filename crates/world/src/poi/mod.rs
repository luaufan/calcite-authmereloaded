mod section;
mod villages;

use std::cell::RefCell;
use std::path::PathBuf;

use calcite_data::poi_type_of_state;
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, shuffle};

use crate::level_data::DATA_VERSION;
use crate::pos_hash::{PosMap, PosSet};
use crate::storage::ChunkStorage;

pub use section::{Added, Occupancy, PoiRecord, PoiSection};
use villages::Villages;

const DEFAULT_DATA_VERSION: i32 = 1945;
const SECTION_SIZE: i32 = 16;

type SectionKey = (i32, i32, i32);

pub struct PoiManager {
    storage: ChunkStorage,
    min_section: i32,
    max_section: i32,
    sections: PosMap<SectionKey, Box<PoiSection>>,
    loaded_chunks: PosSet<(i32, i32)>,
    occupied_chunks: PosSet<(i32, i32)>,
    dirty: Vec<(i32, i32)>,
    villages: RefCell<Villages>,
}

fn section_of([x, y, z]: [i32; 3]) -> SectionKey {
    (x >> 4, y >> 4, z >> 4)
}

fn dist_sqr(pos: [i32; 3], center: [i32; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| f64::from(pos[axis]) - f64::from(center[axis]));
    x * x + y * y + z * z
}

impl PoiManager {
    pub fn new(folder: PathBuf, min_section: i32, max_section: i32) -> PoiManager {
        PoiManager {
            storage: ChunkStorage::new(folder),
            min_section,
            max_section,
            sections: PosMap::default(),
            loaded_chunks: PosSet::default(),
            occupied_chunks: PosSet::default(),
            dirty: Vec::new(),
            villages: RefCell::default(),
        }
    }

    fn set_dirty(&mut self, (x, y, z): SectionKey) {
        self.villages.get_mut().changed((x, y, z));
        if self.sections.contains_key(&(x, y, z))
            && !self.dirty.contains(&(x, z))
        {
            self.dirty.push((x, z));
        }
    }

    fn outside(&self, (_, y, _): SectionKey) -> bool {
        y < self.min_section || y > self.max_section
    }

    fn load(&mut self, key: SectionKey) -> Option<&mut PoiSection> {
        if self.outside(key) {
            return None;
        }
        self.unpack_chunk(key.0, key.2);
        self.sections.get_mut(&key).map(Box::as_mut)
    }

    pub fn prefetch(&mut self, x: i32, z: i32) {
        self.unpack_chunk(x, z);
    }

    fn unpack_chunk(&mut self, x: i32, z: i32) {
        if !self.loaded_chunks.insert((x, z)) {
            return;
        }
        let chunk = self.storage.read(x, z).ok().flatten();
        let version_changed = chunk.as_ref().is_some_and(|chunk| chunk.int("DataVersion").unwrap_or(DEFAULT_DATA_VERSION) < DATA_VERSION);
        let chunk = chunk.map(calcite_datafix::upgrade_poi_chunk);
        let sections = chunk.as_ref().and_then(|chunk| chunk.compound("Sections"));
        for y in self.min_section..=self.max_section {
            let section = sections.and_then(|sections| sections.compound(&y.to_string())).and_then(PoiSection::unpack).map(Box::new);
            let present = section.is_some();
            if let Some(section) = section {
                self.occupied_chunks.insert((x, z));
                self.sections.insert((x, y, z), section);
            }
            self.villages.get_mut().changed((x, y, z));
            if present && version_changed {
                self.set_dirty((x, y, z));
            }
        }
    }

    fn create(&mut self, key: SectionKey) -> &mut PoiSection {
        if self.load(key).is_none() {
            self.sections.insert(key, Box::new(PoiSection::new()));
            self.occupied_chunks.insert((key.0, key.2));
        }
        self.sections.get_mut(&key).map(Box::as_mut).expect("the section exists")
    }

    pub fn add(&mut self, pos: [i32; 3], kind: u16) -> bool {
        let key = section_of(pos);
        if matches!(self.create(key).add(pos, kind), Added::Present) {
            return false;
        }
        self.set_dirty(key);
        true
    }

    pub fn remove(&mut self, pos: [i32; 3]) {
        let key = section_of(pos);
        if self.load(key).is_some_and(|section| section.remove(pos)) {
            self.set_dirty(key);
        }
    }

    pub fn release(&mut self, pos: [i32; 3]) -> bool {
        let key = section_of(pos);
        let Some(released) = self.load(key).and_then(|section| section.release(pos)) else {
            return false;
        };
        self.set_dirty(key);
        released
    }

    pub fn type_at(&mut self, pos: [i32; 3]) -> Option<u16> {
        self.load(section_of(pos)).and_then(|section| section.record(pos)).map(|record| record.kind)
    }

    pub fn record_at(&mut self, pos: [i32; 3]) -> Option<PoiRecord> {
        self.load(section_of(pos)).and_then(|section| section.record(pos)).copied()
    }

    pub fn in_chunk(&mut self, x: i32, z: i32) -> Vec<PoiRecord> {
        let mut found = Vec::new();
        for y in self.min_section..=self.max_section {
            if let Some(section) = self.load((x, y, z)) {
                found.extend(section.records(&|_| true, Occupancy::Any).into_iter().map(|(_, record)| record));
            }
        }
        found
    }

    fn in_square(&mut self, predicate: &impl Fn(u16) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Vec<(SectionKey, usize, PoiRecord)> {
        let chunk_radius = radius.div_euclid(SECTION_SIZE) + 1;
        let (cx, cz) = (center[0] >> 4, center[2] >> 4);
        let mut found = Vec::new();
        for z in cz - chunk_radius..=cz + chunk_radius {
            for x in cx - chunk_radius..=cx + chunk_radius {
                if self.loaded_chunks.contains(&(x, z)) && !self.occupied_chunks.contains(&(x, z)) {
                    continue;
                }
                for y in self.min_section..=self.max_section {
                    let Some(section) = self.load((x, y, z)) else {
                        continue;
                    };
                    for (slot, record) in section.records(predicate, occupancy) {
                        if (record.pos[0] - center[0]).abs() <= radius && (record.pos[2] - center[2]).abs() <= radius {
                            found.push(((x, y, z), slot, record));
                        }
                    }
                }
            }
        }
        found
    }

    pub fn in_square_records(&mut self, predicate: &impl Fn(u16) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Vec<PoiRecord> {
        self.in_square(predicate, center, radius, occupancy).into_iter().map(|(_, _, record)| record).collect()
    }

    pub fn chunk_valid(&mut self, x: i32, z: i32) -> bool {
        (self.min_section..=self.max_section).all(|y| self.load((x, y, z)).is_some_and(|section| section.is_valid()))
    }

    fn in_range_slots(&mut self, predicate: &impl Fn(u16) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Vec<(SectionKey, usize, PoiRecord)> {
        let radius_sqr = f64::from(radius * radius);
        let mut found = self.in_square(predicate, center, radius, occupancy);
        found.retain(|(_, _, record)| dist_sqr(record.pos, center) <= radius_sqr);
        found
    }

    pub fn in_range(&mut self, predicate: &impl Fn(u16) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Vec<PoiRecord> {
        self.in_range_slots(predicate, center, radius, occupancy).into_iter().map(|(_, _, record)| record).collect()
    }

    pub fn count_in_range(&mut self, predicate: &impl Fn(u16) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> usize {
        self.in_range(predicate, center, radius, occupancy).len()
    }

    pub fn find_closest(&mut self, predicate: &impl Fn(u16) -> bool, filter: impl Fn([i32; 3]) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Option<[i32; 3]> {
        let mut closest: Option<([i32; 3], f64)> = None;
        for record in self.in_range(predicate, center, radius, occupancy) {
            if !filter(record.pos) {
                continue;
            }
            let distance = dist_sqr(record.pos, center);
            if closest.is_none_or(|(_, best)| distance < best) {
                closest = Some((record.pos, distance));
            }
        }
        closest.map(|(pos, _)| pos)
    }

    pub fn closest_first(&mut self, predicate: &impl Fn(u16) -> bool, filter: impl Fn([i32; 3]) -> bool, center: [i32; 3], radius: i32, occupancy: Occupancy) -> Vec<PoiRecord> {
        let mut found: Vec<PoiRecord> = self.in_range(predicate, center, radius, occupancy).into_iter().filter(|record| filter(record.pos)).collect();
        found.sort_by(|left, right| dist_sqr(left.pos, center).total_cmp(&dist_sqr(right.pos, center)));
        found
    }

    pub fn take(&mut self, predicate: &impl Fn(u16) -> bool, mut filter: impl FnMut(u16, [i32; 3]) -> bool, center: [i32; 3], radius: i32) -> Option<[i32; 3]> {
        let found = self.in_range_slots(predicate, center, radius, Occupancy::HasSpace);
        let (key, slot, record) = found.into_iter().find(|(_, _, record)| filter(record.kind, record.pos))?;
        if self.load(key).is_some_and(|section| section.acquire(slot)) {
            self.set_dirty(key);
        }
        Some(record.pos)
    }

    pub fn random(&mut self, predicate: &impl Fn(u16) -> bool, filter: impl Fn([i32; 3]) -> bool, occupancy: Occupancy, center: [i32; 3], radius: i32, random: &mut LegacyRandom) -> Option<[i32; 3]> {
        let mut found = self.in_range(predicate, center, radius, occupancy);
        shuffle(&mut found, random);
        found.into_iter().map(|record| record.pos).find(|&pos| filter(pos))
    }

    fn is_village_center(&self, key: SectionKey, village: &impl Fn(u16) -> bool) -> bool {
        self.sections
            .get(&key)
            .is_some_and(|section| !section.records(village, Occupancy::IsOccupied).is_empty())
    }

    pub fn sections_to_village(&self, key: SectionKey, village: &impl Fn(u16) -> bool) -> i32 {
        let mut villages = self.villages.borrow_mut();
        villages.refresh(self.sections.keys().copied(), |section| {
            self.is_village_center(section, village)
        });
        villages.distance(key)
    }

    pub fn check_consistency(&mut self, (x, y, z): SectionKey, states: impl FnOnce() -> Vec<u32>, may_have_poi: bool) {
        let found = || -> Vec<([i32; 3], u16)> {
            let mut found = Vec::new();
            if !may_have_poi {
                return found;
            }
            let states = states();
            for local_z in 0..SECTION_SIZE {
                for local_y in 0..SECTION_SIZE {
                    for local_x in 0..SECTION_SIZE {
                        let index = (local_y << 8 | local_z << 4 | local_x) as usize;
                        if let Some(kind) = poi_type_of_state(states[index]) {
                            found.push(([x * SECTION_SIZE + local_x, y * SECTION_SIZE + local_y, z * SECTION_SIZE + local_z], kind));
                        }
                    }
                }
            }
            found
        };
        let key = (x, y, z);
        if let Some(section) = self.load(key) {
            if section.is_valid() {
                return;
            }
            section.refresh(found());
            self.set_dirty(key);
            return;
        }
        if !may_have_poi {
            return;
        }
        for (pos, kind) in found() {
            self.add(pos, kind);
        }
    }

    fn pack_chunk(&self, x: i32, z: i32) -> Compound {
        let mut sections = Compound::new();
        for y in self.min_section..=self.max_section {
            if let Some(section) = self.sections.get(&(x, y, z)) {
                sections.insert(y.to_string(), Tag::Compound(section.pack()));
            }
        }
        let mut chunk = Compound::new();
        chunk.insert("Sections".to_owned(), Tag::Compound(sections));
        chunk.insert("DataVersion".to_owned(), Tag::Int(DATA_VERSION));
        chunk
    }

    pub fn has_work(&self) -> bool {
        !self.dirty.is_empty()
    }

    pub fn write_next(&mut self) -> Result<(), String> {
        if self.dirty.is_empty() {
            return Ok(());
        }
        let (x, z) = self.dirty.remove(0);
        let chunk = self.pack_chunk(x, z);
        self.storage.write(x, z, &chunk)
    }

    pub fn flush(&mut self, x: i32, z: i32) -> Result<(), String> {
        let Some(index) = self.dirty.iter().position(|&chunk| chunk == (x, z)) else {
            return Ok(());
        };
        self.dirty.remove(index);
        let chunk = self.pack_chunk(x, z);
        self.storage.write(x, z, &chunk)
    }

    pub fn flush_all(&mut self) -> Vec<((i32, i32), String)> {
        let mut failures = Vec::new();
        for (x, z) in std::mem::take(&mut self.dirty) {
            let chunk = self.pack_chunk(x, z);
            if let Err(error) = self.storage.write(x, z, &chunk) {
                failures.push(((x, z), error));
            }
        }
        failures
    }

    pub fn close(&mut self) -> Result<(), String> {
        self.storage.close()
    }
}
