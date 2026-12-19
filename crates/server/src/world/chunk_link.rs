use std::sync::Arc;
use std::time::Duration;

use calcite_structures::StructureStart;

use super::chunk_io::{IoHandle, Scanned};
use super::chunk_report::{ChunkReporter, Storage};
use super::chunk_map::{ChunkPos, ChunkStatus, KINDS, RULES, Stored};
use super::generation::{OriginalMobs, Ran};
use super::loader::{Finished, Outcome, Request};
use super::proto::SavedRetrogen;
use super::structure_check::stored_starts_fixed;
use super::workers::{Background, Dispatch, Job, Results, Work};
use super::Level;

const CHUNK_WAIT: Duration = Duration::from_secs(1);

pub struct ChunkLink {
    level: usize,
    work: Dispatch,
    io: IoHandle,
    results: Arc<Results>,
    mobs: OriginalMobs,
    seed: i64,
}

impl ChunkLink {
    pub fn new(level: usize, work: Dispatch, io: IoHandle, results: Arc<Results>, mobs: OriginalMobs, seed: i64) -> ChunkLink {
        ChunkLink { level, work, io, results, mobs, seed }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn scan(&self, pos: ChunkPos) -> Scanned {
        self.io.scan(self.level, pos)
    }

    pub fn scan_starts(&self, pos: ChunkPos, (dimension, generator): (&str, Option<&str>), reporter: &ChunkReporter) -> Vec<StructureStart> {
        let chunk = match self.scan(pos) {
            Ok(Some(chunk)) => chunk,
            Ok(None) => return Vec::new(),
            Err(error) => {
                crate::log::warn_from(crate::log::IO_THREAD, &format!("Failed to read chunk [{}, {}]\n{error}", pos.0, pos.1));
                reporter.load_failed(crate::log::SERVER_THREAD, Storage::Chunk, pos, &error);
                return Vec::new();
            }
        };
        let fixed = stored_starts_fixed(&chunk, dimension, generator);
        fixed.compound("structures").map_or_else(Vec::new, |saved| super::loader::read_structures(saved, [pos.0, pos.1], self.seed).0)
    }

    fn submit(&self, status: ChunkStatus, job: Job) {
        self.work.send(Work::Generate(status.index() as u8, job));
    }
}

impl Level {
    pub(super) fn attach(&mut self, link: ChunkLink) {
        self.link = Some(link);
    }

    pub(super) fn update_chunk_map(&mut self, mobs: OriginalMobs) -> bool {
        if let Some(link) = &mut self.link {
            link.mobs = mobs;
        }
        self.pump_chunk_map()
    }

    fn pump_chunk_map(&mut self) -> bool {
        let Some(link) = self.link.take() else {
            return false;
        };
        let mut progressed = false;
        for pos in self.chunk_reads.take_touched() {
            self.chunk_map.add_ticket(pos, KINDS.unknown, RULES.levels.full);
        }
        loop {
            if self.chunk_map.update() {
                self.chunk_reads.forget_recent();
                progressed = true;
            }
            for (x, z) in self.chunk_map.take_reads() {
                link.io.read(Request { level: link.level, x, z });
            }
            let steps = self.chunk_map.take_steps();
            if steps.is_empty() {
                break;
            }
            for step in steps {
                match self.run_step(link.level, step, link.mobs) {
                    Ran::Done => {
                        self.step_finished(step);
                        progressed = true;
                    }
                    Ran::Job(job) => link.submit(step.status, job),
                }
            }
        }
        self.link = Some(link);
        self.note_levelled();
        progressed
    }

    pub fn refresh_read_levels(&mut self) {
        if self.chunk_reads.take_stale() {
            self.pump_chunk_map();
        }
    }

    pub fn load_now(&mut self, pos: ChunkPos, status: ChunkStatus) -> bool {
        if self.link.is_none() || !self.chunk_map.can_generate() {
            return false;
        }
        self.chunk_map.add_ticket(pos, KINDS.unknown, RULES.level_of(status));
        self.wait_for_status(pos, status)
    }

    pub fn load_chunk_at(&mut self, [x, y, z]: [i32; 3]) {
        if self.is_inside_build_height(y) {
            self.load_chunk((x >> 4, z >> 4));
        }
    }

    pub fn load_chunk(&mut self, chunk: ChunkPos) {
        if !self.chunks.contains_key(&chunk) {
            self.load_now(chunk, ChunkStatus::Full);
        }
    }

    pub fn wait_for_status(&mut self, pos: ChunkPos, status: ChunkStatus) -> bool {
        if self.link.is_none() || !self.chunk_map.can_generate() {
            return false;
        }
        self.chunk_map.request_status(pos, status);
        while !self.chunk_map.reached(pos, status) {
            if self.pump_chunk_map() {
                continue;
            }
            let Some(link) = &self.link else {
                return false;
            };
            let mut received = link.results.wait_for(link.level, CHUNK_WAIT);
            while let Some(result) = received {
                self.apply_background(result);
                received = self.link.as_ref().and_then(|link| link.results.ready_for(link.level));
            }
        }
        self.pump_chunk_map();
        true
    }

    pub(super) fn apply_background(&mut self, result: Background) {
        match result {
            Background::Loaded(finished) => self.apply_loaded(finished),
            Background::Generated(generated) => {
                let step = generated.step;
                if self.finish_generated(generated) {
                    self.step_finished(step);
                } else {
                    self.chunk_map.step_abandoned(step);
                }
            }
        }
    }

    fn apply_loaded(&mut self, finished: Finished) {
        let position = (finished.x, finished.z);
        self.prefetch_poi(position);
        let stored = match &finished.outcome {
            Outcome::Loaded(_) => Stored::Saved(ChunkStatus::Full),
            Outcome::Partial(proto) => Stored::Saved(proto.status),
            Outcome::Absent => Stored::Missing,
        };
        if !self.chunk_map.read_finished(position, stored) {
            return;
        }
        self.saving.mark_stored(position, stored == Stored::Saved(ChunkStatus::Full));
        if !matches!(finished.outcome, Outcome::Absent) {
            let (starts, references) = finished.structures;
            self.structures.insert(position, starts, references);
        }
        if let Stored::Saved(status) = stored
            && status >= ChunkStatus::StructureStarts
        {
            self.structures_available(position);
        }
        match finished.outcome {
            Outcome::Loaded(chunk) => {
                self.blending.loaded(position, chunk.kept.blending_data.as_ref());
                self.insert_loaded(position, chunk, true);
                self.mark_unsaved(position);
                self.light_loaded(position.0, position.1);
            }
            Outcome::Partial(proto) => {
                self.blending.loaded(position, proto.chunk.kept.blending_data.as_ref());
                let status = proto.status;
                let keeps_light = proto.retrogen.as_ref().is_some_and(SavedRetrogen::keeps_light);
                self.check_poi_consistency(position, &proto.chunk);
                self.protos.insert(position, *proto);
                if status >= ChunkStatus::InitializeLight || keeps_light {
                    self.light_generated(position, status < ChunkStatus::Light);
                }
            }
            Outcome::Absent => {}
        }
    }
}
