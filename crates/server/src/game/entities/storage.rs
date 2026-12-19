use std::collections::BTreeSet;

use calcite_nbt::{Compound, Tag};
use calcite_world::DATA_VERSION;

use super::save_problems::report_save;
use super::{Entities, Entity, load_tree_reporting, read_kind, report_problems};
use crate::game::value_input::Input;
use crate::game::{Game, Problems};
use crate::world::LoadedEntities;
use crate::world::chunk_map::FullStatus;

type ChunkPos = (i32, i32);

const STORAGE_SOURCE: (&str, &str) = ("net.minecraft.world.level.chunk.storage.EntityStorage", ".Entities");
const WORLDGEN_SOURCE: (&str, &str) = ("net.minecraft.world.level.chunk.status.ChunkStatusTasks", "");

#[derive(Default)]
pub struct Residence {
    empty: crate::world::pos_hash::PosSet<ChunkPos>,
    loaded: crate::world::pos_hash::PosSet<ChunkPos>,
    pending: crate::world::pos_hash::PosSet<ChunkPos>,
    unloading: BTreeSet<ChunkPos>,
    inbox: Vec<Arrived>,
}

struct Arrived {
    chunk: ChunkPos,
    stored: bool,
    entities: Vec<Entity>,
}

impl Entities {
    pub fn entities_loaded(&self) -> &crate::world::pos_hash::PosSet<ChunkPos> {
        &self.residence.loaded
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stored {
    Kept,
    Unloaded,
    Waiting,
}

impl Entities {
    fn saved_roots(&self, chunk: ChunkPos) -> Vec<i32> {
        self.sections
            .by_chunk()
            .filter(|(each, _)| *each == chunk)
            .flat_map(|(_, ids)| ids.iter().copied())
            .filter(|&id| self.get(id).is_some_and(|entity| !entity.removed && entity.vehicle.is_none() && !self.carries_one_player(id)))
            .collect()
    }

    pub fn carries_one_player(&self, id: i32) -> bool {
        self.player_passengers(id) == 1
    }

    fn passengers_and_self(&self, id: i32, out: &mut Vec<i32>) {
        if let Some(entity) = self.get(id) {
            for &passenger in &entity.passengers {
                self.passengers_and_self(passenger, out);
            }
        }
        if !self.has_player(id) {
            out.push(id);
        }
    }

    fn chunks_to_save(&self) -> BTreeSet<ChunkPos> {
        let mut chunks: BTreeSet<ChunkPos> =
            self.sections.by_chunk().filter(|(_, ids)| ids.iter().any(|id| !self.has_player(*id))).map(|(chunk, _)| chunk).collect();
        chunks.extend(self.residence.loaded.iter().copied());
        chunks
    }
}

fn chunk_tag((x, z): ChunkPos, entities: Vec<Compound>) -> Compound {
    let mut tag = Compound::new();
    tag.insert("DataVersion".to_owned(), Tag::Int(DATA_VERSION));
    tag.insert("Entities".to_owned(), Tag::List(entities.into_iter().map(Tag::Compound).collect()));
    tag.insert("Position".to_owned(), Tag::IntArray(vec![x, z]));
    tag.into_java_order()
}

impl Game {
    pub(in crate::game) fn add_loaded_entities(&mut self, loaded: Vec<LoadedEntities>) {
        for LoadedEntities { level, chunk, stored, entities } in loaded {
            let mut entities = self.deserialize_entities(chunk, STORAGE_SOURCE, entities);
            self.settle_loaded_batch(level, &mut entities);
            self.entities[level].residence.inbox.push(Arrived { chunk, stored, entities });
        }
    }

    fn deserialize_entities(&mut self, (x, z): ChunkPos, (logger, list): (&str, &str), tags: Vec<Compound>) -> Vec<Entity> {
        let mut entities = Vec::new();
        let mut problems = Problems::new(&format!("chunk@[{x}, {z}]"));
        for (index, tag) in tags.into_iter().enumerate() {
            let difficulty = self.shared.difficulty();
            let shared = &mut self.shared;
            let element = format!("{list}[{index}]");
            let tree = problems.within(element, |problems| {
                let kind = read_kind(&mut Input::new(&tag, problems))?;
                load_tree_reporting(kind, &tag, (None, &mut *shared), problems, Some(difficulty))
            });
            entities.extend(tree.into_iter().flatten());
        }
        report_problems(logger, &problems);
        entities
    }

    pub(in crate::game) fn process_pending_loads(&mut self, level: usize) {
        let inbox = std::mem::take(&mut self.entities[level].residence.inbox);
        for Arrived { chunk, stored, entities } in inbox {
            let residence = &mut self.entities[level].residence;
            residence.pending.remove(&chunk);
            residence.loaded.insert(chunk);
            if !stored {
                residence.empty.insert(chunk);
            }
            self.add_loaded_trees(level, entities);
        }
    }

    pub(in crate::game) fn add_loaded_trees(&mut self, level: usize, entities: Vec<Entity>) {
        for entity in entities {
            if entity.removed || self.entities[level].has_uuid(entity.uuid) {
                continue;
            }
            self.spawn_entity(level, entity);
        }
    }

    pub(in crate::game) fn add_all_worldgen_entities(&mut self) {
        for level in 0..self.entities.len() {
            self.add_worldgen_entities(level);
        }
    }

    pub(in crate::game) fn add_worldgen_entities(&mut self, level: usize) {
        let generated = self.shared.world.levels[level].take_worldgen_entities();
        for _ in 0..generated.created {
            self.shared.next_entity_id();
        }
        for (chunk, tags) in generated.chunks {
            let mut entities = self.deserialize_entities(chunk, WORLDGEN_SOURCE, tags);
            self.settle_loaded_batch(level, &mut entities);
            self.add_loaded_trees(level, entities);
        }
    }

    fn request_entity_load(&mut self, level: usize, chunk: ChunkPos) {
        let residence = &mut self.entities[level].residence;
        residence.pending.insert(chunk);
        if residence.empty.contains(&chunk) {
            residence.inbox.push(Arrived { chunk, stored: false, entities: Vec::new() });
        } else {
            self.shared.world.read_entities(level, chunk);
        }
    }

    fn store_chunk(&mut self, level: usize, chunk: ChunkPos, unload: bool) -> Stored {
        let store = &self.entities[level];
        if store.residence.pending.contains(&chunk) {
            return Stored::Waiting;
        }
        let roots = store.saved_roots(chunk);
        let loaded = store.residence.loaded.contains(&chunk);
        if roots.is_empty() {
            if loaded && self.entities[level].residence.empty.insert(chunk) {
                self.shared.world.save_entities(level, chunk, None);
            }
            return if unload { Stored::Unloaded } else { Stored::Kept };
        }
        if !loaded {
            self.request_entity_load(level, chunk);
            return Stored::Waiting;
        }
        let mut problems = Problems::new(&format!("chunk@[{}, {}]", chunk.0, chunk.1));
        for entity in roots.iter().filter_map(|&id| store.get(id)) {
            problems.within(entity.described(&self.shared.world.data.level_name), |problems| report_save(entity, problems));
        }
        report_problems(STORAGE_SOURCE.0, &problems);
        let saved: Vec<Compound> = roots.iter().filter_map(|&id| store.save_root(id)).collect();
        self.shared.world.save_entities(level, chunk, Some(chunk_tag(chunk, saved)));
        self.entities[level].residence.empty.remove(&chunk);
        if !unload {
            return Stored::Kept;
        }
        for root in roots {
            self.unload_tree(level, root);
        }
        Stored::Unloaded
    }

    pub(in crate::game) fn unload_tree(&mut self, level: usize, root: i32) {
        let mut tree = Vec::new();
        self.entities[level].passengers_and_self(root, &mut tree);
        for id in tree {
            let leaving = self.leaving_waypoint(level, id);
            self.entities[level].forget(id);
            self.sync_frame(level, id);
            self.stop_tracking_entity(level, id);
            self.untrack_left_waypoint(level, id, leaving);
        }
    }

    fn unload_chunk(&mut self, level: usize, chunk: ChunkPos) -> bool {
        if self.store_chunk(level, chunk, true) == Stored::Waiting {
            return false;
        }
        self.entities[level].residence.loaded.remove(&chunk);
        true
    }

    fn note_entity_visibility(&mut self, level: usize) {
        for (chunk, status) in self.shared.world.levels[level].chunk_map.take_shown() {
            let shown = status >= FullStatus::Full;
            self.entities[level].set_chunk_ticking(chunk, status == FullStatus::EntityTicking);
            self.apply_tracking_changes(level);
            self.chunk_accessibility(level, chunk, shown);
            let residence = &mut self.entities[level].residence;
            if !shown {
                residence.unloading.insert(chunk);
                continue;
            }
            residence.unloading.remove(&chunk);
            if !residence.loaded.contains(&chunk) && !residence.pending.contains(&chunk) {
                self.request_entity_load(level, chunk);
            }
        }
    }

    pub(in crate::game) fn note_all_entity_visibility(&mut self) {
        for level in 0..self.entities.len() {
            self.note_entity_visibility(level);
        }
    }

    pub(in crate::game) fn wait_for_entities(&mut self, level: usize, (x, z): ChunkPos, radius: i32) {
        loop {
            self.process_pending_loads(level);
            self.run_chunk_reports();
            let chunk_map = &self.shared.world.levels[level].chunk_map;
            let loaded = &self.entities[level].residence.loaded;
            let waiting = (x - radius..=x + radius).flat_map(|x| (z - radius..=z + radius).map(move |z| (x, z)));
            if waiting.filter(|chunk| chunk_map.awaits_entities(*chunk)).all(|chunk| loaded.contains(&chunk)) {
                return;
            }
            let arrived = self.shared.world.wait_for_entities();
            self.add_loaded_entities(arrived);
            self.mark_ready_chunks();
            self.note_all_entity_visibility();
        }
    }

    pub(in crate::game) fn manage_entities(&mut self, level: usize) {
        self.process_pending_loads(level);
        self.add_worldgen_entities(level);
        self.note_entity_visibility(level);
        let unloading: Vec<ChunkPos> = self.entities[level].residence.unloading.iter().copied().collect();
        for chunk in unloading {
            let hidden = !self.shared.world.levels[level].chunk_map.entities_shown(chunk);
            if !hidden || self.unload_chunk(level, chunk) {
                self.entities[level].residence.unloading.remove(&chunk);
            }
        }
    }

    pub(in crate::game) fn close_entities(&mut self) {
        let mut left: Vec<BTreeSet<ChunkPos>> = Vec::new();
        for level in 0..self.entities.len() {
            self.note_entity_visibility(level);
            left.push(self.entities[level].chunks_to_save());
        }
        loop {
            for (level, chunks) in left.iter_mut().enumerate() {
                self.process_pending_loads(level);
                let pending = std::mem::take(chunks);
                *chunks = pending.into_iter().filter(|&chunk| !self.save_chunk(level, chunk)).collect();
            }
            if left.iter().all(BTreeSet::is_empty) {
                return;
            }
            let arrived = self.shared.world.wait_for_entities();
            self.add_loaded_entities(arrived);
        }
    }

    pub(in crate::game) fn save_entities(&mut self) {
        for level in 0..self.entities.len() {
            self.note_entity_visibility(level);
            for chunk in self.entities[level].chunks_to_save() {
                self.save_chunk(level, chunk);
            }
        }
    }

    fn save_chunk(&mut self, level: usize, chunk: ChunkPos) -> bool {
        if self.shared.world.levels[level].chunk_map.entities_shown(chunk) {
            return self.store_chunk(level, chunk, false) != Stored::Waiting;
        }
        let unloaded = self.unload_chunk(level, chunk);
        if unloaded {
            self.entities[level].residence.unloading.remove(&chunk);
        }
        unloaded
    }
}
