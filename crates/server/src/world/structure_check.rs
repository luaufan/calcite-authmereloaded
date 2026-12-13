use std::collections::HashMap;

use calcite_data::identifier;
use calcite_nbt::{Compound, Tag};
use calcite_structures::definition::structure_index;

use super::chunk_io::Scanned;
use super::chunk_map::ChunkStatus;

type ChunkPos = (i32, i32);

const STORAGE_MISSES_LIMIT: usize = 131_072;
type Selector = (&'static [&'static str], fn(&Tag) -> bool);

const SCANNED_FIELDS: [Selector; 5] = [
    (&["Level", "Structures", "Starts"], is_compound),
    (&["structures", "starts"], is_compound),
    (&["status"], is_string),
    (&["Status"], is_string),
    (&["Level", "Status"], is_string),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    NotPresent,
    Present,
    LoadNeeded,
}

#[derive(Default)]
pub struct StructureCheck {
    loaded: crate::world::pos_hash::PosMap<ChunkPos, Vec<(usize, i32)>>,
    without_starts_in_storage: crate::world::pos_hash::PosSet<ChunkPos>,
    feature_checks: HashMap<usize, HashMap<ChunkPos, bool>>,
}

pub struct StartQuery {
    pub pos: ChunkPos,
    pub structure: usize,
    pub require_unreferenced: bool,
}

impl StructureCheck {
    pub fn check_start(
        &mut self,
        query: &StartQuery,
        scan: impl FnOnce() -> Scanned,
        passes_restrictions: bool,
        can_create: impl FnOnce() -> bool,
    ) -> Presence {
        if let Some(known) = self.loaded.get(&query.pos) {
            return presence(known, query);
        }
        if !self.without_starts_in_storage.contains(&query.pos) {
            if let Some(stored) = self.load_from_storage(query, scan) {
                return stored;
            }
            if self.without_starts_in_storage.len() >= STORAGE_MISSES_LIMIT {
                self.without_starts_in_storage.clear();
            }
            self.without_starts_in_storage.insert(query.pos);
        }
        if !passes_restrictions {
            return Presence::NotPresent;
        }
        let creatable = *self.feature_checks.entry(query.structure).or_default().entry(query.pos).or_insert_with(can_create);
        if creatable { Presence::LoadNeeded } else { Presence::NotPresent }
    }

    fn load_from_storage(&mut self, query: &StartQuery, scan: impl FnOnce() -> Scanned) -> Option<Presence> {
        let tag = match scan() {
            Ok(tag) => tag?,
            Err(error) => {
                crate::log::warn_from(crate::log::IO_THREAD, &format!("Failed to bulk scan chunk [{}, {}]\n{error}", query.pos.0, query.pos.1));
                crate::log::warn(&format!("Failed to read chunk [{}, {}]\n{error}", query.pos.0, query.pos.1));
                return Some(Presence::LoadNeeded);
            }
        };
        let known = stored_starts(&tag)?;
        let result = presence(&known, query);
        self.store_full(query.pos, known);
        Some(result)
    }

    pub fn on_structure_load(&mut self, pos: ChunkPos, starts: Vec<(usize, i32)>) {
        self.store_full(pos, starts);
    }

    fn store_full(&mut self, pos: ChunkPos, starts: Vec<(usize, i32)>) {
        self.loaded.insert(pos, starts);
        for checks in self.feature_checks.values_mut() {
            checks.remove(&pos);
        }
        self.without_starts_in_storage.remove(&pos);
    }

    pub fn increment_reference(&mut self, pos: ChunkPos, structure: usize) {
        let counts = self.loaded.entry(pos).or_default();
        match counts.iter_mut().find(|(known, _)| *known == structure) {
            Some((_, references)) => *references += 1,
            None => counts.push((structure, 1)),
        }
        self.without_starts_in_storage.remove(&pos);
    }
}

fn presence(known: &[(usize, i32)], query: &StartQuery) -> Presence {
    match known.iter().find(|(structure, _)| *structure == query.structure) {
        Some(&(_, references)) if !query.require_unreferenced || references == 0 => Presence::Present,
        _ => Presence::NotPresent,
    }
}

pub fn stored_starts_fixed(chunk: &Compound, dimension: &str, generator: Option<&str>) -> Compound {
    let mut collected = Compound::new();
    if let Some(version @ Tag::Int(_)) = chunk.get("DataVersion") {
        collected.insert("DataVersion".to_owned(), version.copy());
    }
    for (path, wanted) in SCANNED_FIELDS {
        collect(chunk, path, wanted, &mut collected);
    }
    calcite_datafix::upgrade_chunk(collected, dimension, generator)
}

fn is_compound(tag: &Tag) -> bool {
    matches!(tag, Tag::Compound(_))
}

fn is_string(tag: &Tag) -> bool {
    matches!(tag, Tag::String(_))
}

fn collect(from: &Compound, path: &[&str], wanted: fn(&Tag) -> bool, into: &mut Compound) {
    let Some((&last, parents)) = path.split_last() else { return };
    let mut source = from;
    for &key in parents {
        let Some(child) = source.compound(key) else { return };
        source = child;
    }
    let Some(found) = source.get(last).filter(|found| wanted(found)) else { return };
    let mut target = into;
    for &key in parents {
        if !matches!(target.get(key), Some(Tag::Compound(_))) {
            target.insert(key.to_owned(), Tag::Compound(Compound::new()));
        }
        let Some(Tag::Compound(child)) = target.get_mut(key) else { return };
        target = child;
    }
    target.insert(last.to_owned(), found.copy());
}

fn stored_starts(chunk: &Compound) -> Option<Vec<(usize, i32)>> {
    let status = chunk.string("status").and_then(ChunkStatus::read).unwrap_or(ChunkStatus::Empty);
    if status <= ChunkStatus::StructureStarts {
        return None;
    }
    let starts = chunk.compound("structures")?.compound("starts")?;
    let mut known = Vec::new();
    for (key, tag) in starts.iter() {
        let Some(structure) = identifier::parse(key).as_deref().and_then(structure_index) else {
            continue;
        };
        let Tag::Compound(start) = tag else {
            continue;
        };
        known.push((structure, start.int("references").unwrap_or(0)));
    }
    Some(known)
}
