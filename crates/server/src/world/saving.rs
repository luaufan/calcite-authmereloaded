use std::sync::Arc;

use calcite_world::SavedParts;

use super::chunk_io::{Payload, SaveJob};
use super::chunk_report::Storage;
use super::{Level, Slot, World};

const EAGER_SAVES_PER_TICK: usize = 20;
const SAVE_INTERVAL_MILLIS: u64 = 10_000;

type ChunkPos = (i32, i32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChunkSave {
    Autosave,
    Flush,
    Closing,
}

#[derive(Default)]
pub struct ChunkSaving {
    eager: Vec<ChunkPos>,
    queued: crate::world::pos_hash::PosSet<ChunkPos>,
    next_save: crate::world::pos_hash::PosMap<ChunkPos, u64>,
    stored_full: crate::world::pos_hash::PosMap<ChunkPos, bool>,
}

impl ChunkSaving {
    fn queue(&mut self, chunk: ChunkPos) {
        if self.queued.insert(chunk) {
            self.eager.push(chunk);
        }
    }

    pub(super) fn note_unsaved(&mut self, chunk: ChunkPos, unsaved: &mut bool) {
        if !*unsaved {
            *unsaved = true;
            self.queue(chunk);
        }
    }

    pub(super) fn mark_stored(&mut self, chunk: ChunkPos, full: bool) {
        self.stored_full.insert(chunk, full);
    }

    pub(super) fn existing_chunk_full(&self, chunk: ChunkPos) -> bool {
        self.stored_full.get(&chunk).copied().unwrap_or(false)
    }

    pub(super) fn forget(&mut self, chunk: ChunkPos) {
        self.queued.remove(&chunk);
        self.next_save.remove(&chunk);
    }
}

impl Level {
    pub fn mark_unsaved(&mut self, chunk: ChunkPos) {
        if let Some(crate::world::chunk_slots::Kept { unsaved, .. }) = self.chunks.kept_mut(&chunk) {
            self.saving.note_unsaved(chunk, unsaved);
        }
    }

    pub(super) fn note_levelled(&mut self) {
        for pos in self.chunk_map.take_levelled() {
            if let Some(crate::world::chunk_slots::Kept { imposter, .. }) = self.chunks.kept_mut(&pos) {
                *imposter = false;
            }
        }
    }

    fn is_unsaved(&self, chunk: ChunkPos) -> bool {
        matches!(self.chunks.get(&chunk), Some(Slot { unsaved: true, .. }))
    }

    pub(super) fn save(&mut self, index: usize, chunk: ChunkPos, game_time: i64) -> Option<SaveJob> {
        if let Err(error) = self.poi.get_mut().flush(chunk.0, chunk.1) {
            self.poi_save_failed(chunk, &error);
        }
        self.note_levelled();
        if !self.is_unsaved(chunk) || matches!(self.chunks.get(&chunk), Some(Slot { imposter: true, .. })) {
            return None;
        }
        self.sync_column_light(chunk);
        let (block_ticks, fluid_ticks) = self.packed_ticks(chunk);
        let structures = self.structures.save(chunk);
        let Some(crate::world::chunk_slots::Kept {
            chunk: data,
            entities,
            unsaved,
            worldgen_heights,
            ..
        }) = self.chunks.kept_mut(&chunk)
        else {
            return None;
        };
        if !*unsaved {
            return None;
        }
        *unsaved = false;
        self.saving.mark_stored(chunk, true);
        Some(SaveJob {
            level: index,
            pos: chunk,
            payload: Payload::Full {
                chunk: Arc::clone(data),
                parts: SavedParts {
                    block_entities: entities.in_save_order().into_iter().map(|entity| entity.save_for_chunk()).collect(),
                    block_ticks,
                    fluid_ticks,
                    structures,
                    worldgen_heightmaps: worldgen_heights.primed(),
                    noise_biomes: None,
                },
            },
            game_time,
        })
    }

    fn save_if_needed(&mut self, index: usize, chunk: ChunkPos, now: u64, game_time: i64) -> Option<SaveJob> {
        if !self.chunk_map.was_accessible_since_save(chunk) || !self.chunk_map.is_ready_for_saving(chunk) {
            return None;
        }
        if !self.is_unsaved(chunk) || now < self.saving.next_save.get(&chunk).copied().unwrap_or(0) {
            return None;
        }
        let job = self.save(index, chunk, game_time);
        self.chunk_map.refresh_accessibility(chunk);
        let job = job?;
        self.saving.next_save.insert(chunk, now + SAVE_INTERVAL_MILLIS);
        Some(job)
    }

    fn save_accessible(&mut self, index: usize, chunk: ChunkPos, game_time: i64) -> Option<SaveJob> {
        if !self.chunk_map.was_accessible_since_save(chunk) {
            return None;
        }
        self.chunk_map.refresh_accessibility(chunk);
        self.save(index, chunk, game_time)
    }

    fn save_eagerly(&mut self, index: usize, now: u64, game_time: i64) -> Vec<SaveJob> {
        let mut jobs = Vec::new();
        let mut kept = Vec::with_capacity(self.saving.eager.len());
        for chunk in std::mem::take(&mut self.saving.eager) {
            if jobs.len() >= EAGER_SAVES_PER_TICK {
                kept.push(chunk);
                continue;
            }
            if !self.is_unsaved(chunk) {
                self.saving.queued.remove(&chunk);
                continue;
            }
            match self.save_if_needed(index, chunk, now, game_time) {
                Some(job) => {
                    self.saving.queued.remove(&chunk);
                    jobs.push(job);
                }
                None => kept.push(chunk),
            }
        }
        self.saving.eager = kept;
        jobs
    }

    fn save_all(&mut self, index: usize, mode: ChunkSave, now: u64, game_time: i64) -> Vec<SaveJob> {
        let chunks: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        if mode == ChunkSave::Autosave {
            self.saving.next_save.clear();
        }
        let jobs: Vec<SaveJob> = chunks
            .into_iter()
            .filter_map(|chunk| match mode {
                ChunkSave::Autosave => self.save_if_needed(index, chunk, now, game_time),
                ChunkSave::Flush => self.save_accessible(index, chunk, game_time),
                ChunkSave::Closing => self.save(index, chunk, game_time),
            })
            .collect();
        if mode != ChunkSave::Autosave {
            for (chunk, error) in self.poi.get_mut().flush_all() {
                self.poi_save_failed(chunk, &error);
            }
        }
        jobs
    }

    fn poi_save_failed(&self, (x, z): ChunkPos, error: &str) {
        crate::log::error_from(crate::log::IO_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
        self.reporter.save_failed(crate::log::IO_THREAD, Storage::Poi, (x, z), error);
    }
}

impl World {
    pub fn save_chunks_eagerly(&mut self, index: usize, now: u64) {
        let game_time = self.data.game_time;
        for job in self.levels[index].save_eagerly(index, now, game_time) {
            self.io.save(job);
        }
    }

    pub fn save_chunks(&mut self, mode: ChunkSave, now: u64) {
        let game_time = self.data.game_time;
        for index in 0..self.levels.len() {
            for job in self.levels[index].save_all(index, mode, now, game_time) {
                self.io.save(job);
            }
        }
        if mode != ChunkSave::Autosave {
            self.io.flush();
        }
    }

    pub fn close_chunk_writer(&mut self) {
        self.io.close();
        for level in &mut self.levels {
            if let Err(error) = level.poi.get_mut().close() {
                crate::log::error(&format!("Failed to close poi storage: {error}"));
            }
        }
    }
}
