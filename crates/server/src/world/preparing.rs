use std::collections::HashSet;

use super::chunk_map::{ChunkPos, ChunkStatus};
use super::load_progress::LoadProgress;
use super::World;
use crate::embedded::{LoadingView, Stage};

pub struct Preparing {
    progress: LoadProgress,
    pending: Vec<(usize, ChunkPos)>,
}

impl World {
    pub fn start_preparing(&mut self) -> Preparing {
        let mut progress = LoadProgress::default();
        if !self.data.initialized {
            self.set_initial_spawn(&mut progress);
            self.data.initialized = true;
        }
        let (level, chunk) = self.loading.as_ref().and_then(LoadingView::preferred_focus).unwrap_or_else(|| self.spawn_focus());
        self.report_load_focus(level, chunk);
        let pending = self.activate_saved_tickets();
        progress.start_initial_chunks(pending.len() as i32);
        self.report_load_start(Stage::LoadInitialChunks, pending.len() as i32);
        Preparing { progress, pending }
    }

    pub fn prepare_step(&mut self, preparing: &mut Preparing) -> bool {
        let total = preparing.pending.len() as i32;
        let ready = preparing.pending.iter().filter(|&&(level, pos)| self.levels[level].chunk_map.reached(pos, ChunkStatus::Full)).count() as i32;
        preparing.progress.update_initial_chunks(ready, total);
        self.report_load_update(Stage::LoadInitialChunks, ready, total);
        self.post_process_ready_chunks();
        if ready == total {
            return true;
        }
        self.wait_for_chunk();
        false
    }

    pub fn finish_preparing(&mut self, preparing: Preparing) {
        let mut progress = preparing.progress;
        progress.finish_initial_chunks();
        self.report_load_finish(Stage::LoadInitialChunks);
        self.update_respawn_data();
    }

    fn spawn_focus(&self) -> (usize, ChunkPos) {
        let spawn = &self.data.spawn;
        (self.level_index(&spawn.dimension).unwrap_or(0), (spawn.x >> 4, spawn.z >> 4))
    }

    fn post_process_ready_chunks(&mut self) {
        let game_time = self.data.game_time;
        for level in &mut self.levels {
            for chunk in level.chunk_map.take_ready() {
                level.post_process_generation(chunk, game_time);
            }
        }
    }

    fn activate_saved_tickets(&mut self) -> Vec<(usize, ChunkPos)> {
        let mut pending = Vec::new();
        let saved = std::mem::take(&mut self.saved_tickets);
        self.update_chunk_maps();
        for (index, tickets) in saved.into_iter().enumerate() {
            let chunk_map = &mut self.levels[index].chunk_map;
            let before: HashSet<ChunkPos> = chunk_map.full_level_chunks().into_iter().collect();
            chunk_map.restore_tickets(tickets);
            chunk_map.update();
            pending.extend(chunk_map.full_level_chunks().into_iter().filter(|pos| !before.contains(pos)).map(|pos| (index, pos)));
        }
        self.update_chunk_maps();
        pending
    }
}
