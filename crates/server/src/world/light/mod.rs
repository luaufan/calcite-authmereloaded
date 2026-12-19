mod changes;
mod generated;
mod packet;
mod region;
mod sync;
mod tasks;
mod view;
mod worker;

use std::cell::Cell;
use std::sync::Arc;

use calcite_data::{BlockState, DimensionType};
use calcite_lighting::{ChunkSkyLightSources, ColumnLight, DataLayer, LightLayer, has_different_light_properties};

use super::blocks::Pos;
use super::chunk_map::ChunkMap;
use super::{Level, Slot, World};
use crate::world::pos_hash::{PosMap, PosSet};
use changes::LightChanges;
use view::ChunkView;
use tasks::BATCH;
use worker::{Event, LightCmd, LightDone, LightThread};

pub use generated::{LightEdits, light_edits};
pub use packet::write_light_data;
pub use view::LightBlocks;

const FULL_SKY: i32 = 15;

pub fn sky_light_sources(chunk: &calcite_world::Chunk) -> ChunkSkyLightSources {
    let mut sources = ChunkSkyLightSources::new(chunk.min_y);
    sources.fill_from(&ChunkView::of(chunk));
    sources
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Initializing(bool),
    Initialized(bool),
    Lighting,
    Lit,
}

pub struct LevelLight {
    min_y: i32,
    height: i32,
    has_sky_light: bool,
    pub(super) min_light_section: i32,
    pub(super) max_light_section: i32,
    pub(super) light_section_count: usize,
    worker: Option<LightThread>,
    queued: usize,
    has_work: bool,
    edits: worker::BlockEdits,
    pub(super) columns: PosMap<(i32, i32), ColumnLight>,
    pub(super) precomputed: PosMap<(i32, i32), (ChunkSkyLightSources, LightBlocks)>,
    pub(super) status: PosMap<(i32, i32), Status>,
    pub(super) pending_sync: PosSet<(i32, i32)>,
    changes: LightChanges,
    version: u64,
    last_brightness: Cell<(Pos, i32, u64, i32)>,
}

impl LevelLight {
    pub fn new(dimension: &DimensionType) -> LevelLight {
        let min_section_y = dimension.min_y >> 4;
        let section_count = dimension.height >> 4;
        let min_light_section = min_section_y - 1;
        let max_light_section = min_light_section + section_count + 2;
        let light_section_count = (max_light_section - min_light_section) as usize;
        LevelLight {
            min_y: dimension.min_y,
            height: dimension.height,
            has_sky_light: dimension.has_skylight,
            min_light_section,
            max_light_section,
            light_section_count,
            worker: None,
            queued: 0,
            has_work: false,
            edits: Default::default(),
            columns: Default::default(),
            precomputed: Default::default(),
            status: Default::default(),
            pending_sync: Default::default(),
            changes: LightChanges::default(),
            version: 1,
            last_brightness: Cell::new(([0; 3], 0, 0, 0)),
        }
    }

    pub fn has_sky_light(&self) -> bool {
        self.has_sky_light
    }

    pub fn min_light_section(&self) -> i32 {
        self.min_light_section
    }

    pub fn light_section_count(&self) -> usize {
        self.light_section_count
    }

    pub fn column(&self, pos: (i32, i32)) -> Option<&ColumnLight> {
        self.columns.get(&pos)
    }

    fn worker(&mut self) -> &LightThread {
        let (min_y, height, has_sky_light) = (self.min_y, self.height, self.has_sky_light);
        self.worker.get_or_insert_with(|| LightThread::start(min_y, height, has_sky_light))
    }

    fn light_correct(&self, chunk: (i32, i32)) -> bool {
        match self.status.get(&chunk) {
            Some(Status::Initializing(lighted) | Status::Initialized(lighted)) => *lighted,
            Some(Status::Lit) => true,
            Some(Status::Lighting) | None => false,
        }
    }

    fn is_initialized(&self, chunk: (i32, i32)) -> bool {
        !matches!(self.status.get(&chunk), None | Some(Status::Initializing(_)))
    }

    fn has_light_work(&self) -> bool {
        self.has_work || self.queued > 0 || !self.edits.checks.is_empty()
    }

    fn is_ticking(&self, slots: &PosMap<(i32, i32), Slot>, chunk_map: &ChunkMap, (x, z): (i32, i32)) -> bool {
        chunk_map.is_ticking((x, z))
            && neighborhood(x, z).all(|chunk| {
                matches!(slots.get(&chunk), Some(Slot::Loaded { .. }))
                    && matches!(self.status.get(&chunk), Some(Status::Initialized(_) | Status::Lit))
            })
    }
}

impl World {
    pub fn update_light(&mut self) {
        for level in &mut self.levels {
            level.update_light();
        }
    }

    pub fn has_light_work(&self) -> bool {
        self.levels.iter().any(|level| level.light.has_light_work())
    }
}

impl Level {
    pub(super) fn light_loaded(&mut self, x: i32, z: i32) {
        self.load_light_chunk(x, z, false);
    }

    pub(super) fn load_light_chunk(&mut self, x: i32, z: i32, held: bool) {
        let chunk = match (self.chunks.get(&(x, z)), self.protos.get(&(x, z))) {
            (Some(Slot::Loaded { chunk, .. }), _) => chunk.as_ref(),
            (None, Some(proto)) => &proto.chunk,
            (None, None) => return,
        };
        let (sources, blocks) = self
            .light
            .precomputed
            .remove(&(x, z))
            .unwrap_or_else(|| (sky_light_sources(chunk), LightBlocks::from_chunk(chunk)));
        let has_sky = self.light.has_sky_light;
        let min_section = self.light.min_light_section;
        let mut saved = Vec::new();
        for (index, (block, sky)) in chunk.block_light.iter().zip(&chunk.sky_light).enumerate() {
            let (block, sky) = (block.as_ref(), sky.as_ref().filter(|_| has_sky));
            if block.is_none() && sky.is_none() {
                continue;
            }
            let section_y = min_section + index as i32;
            if let Some(bytes) = block {
                saved.push((LightLayer::Block, section_y, DataLayer::from_shared(Arc::clone(bytes))));
            }
            if let Some(bytes) = sky {
                saved.push((LightLayer::Sky, section_y, DataLayer::from_shared(Arc::clone(bytes))));
            }
        }
        let lighted = chunk.kept.light_correct;
        let tasks = if saved.is_empty() { 2 } else { saved.len() + 3 };
        self.light.status.insert((x, z), Status::Initializing(lighted));
        self.send_light(LightCmd::Load { pos: (x, z), blocks, sources, saved, lighted, held }, tasks, true);
    }

    pub(super) fn light_block_changed(&mut self, [x, y, z]: Pos, old: BlockState, new: BlockState, emptiness_changed: bool) {
        let light_changed = has_different_light_properties(old, new);
        if !emptiness_changed && !light_changed {
            return;
        }
        let chunk_pos = (x >> 4, z >> 4);
        let section_idx = ((y - self.light.min_y) >> 4) as usize;
        let section_blocks = match self.chunks.get(&chunk_pos) {
            Some(Slot::Loaded { chunk, .. }) => chunk
                .sections
                .get(section_idx)
                .and_then(|section| (!section.has_only_air()).then(|| section.blocks.clone())),
            None => None,
        };
        let edits = &mut self.light.edits;
        edits.sections.insert((chunk_pos.0, section_idx, chunk_pos.1), section_blocks);
        if emptiness_changed {
            edits.checks.push(worker::Check::Section([x >> 4, y >> 4, z >> 4], new.is_air()));
        }
        if light_changed {
            edits.checks.push(worker::Check::Block([x, y, z]));
        }
        if self.light.queued + self.light.edits.checks.len() >= BATCH {
            self.publish_light_edits();
            self.report_light();
        }
    }

    fn publish_light_edits(&mut self) {
        if self.light.edits.checks.is_empty() && self.light.edits.sections.is_empty() {
            return;
        }
        let edits = std::mem::take(&mut self.light.edits);
        let tasks = edits.checks.len();
        self.light.queued += tasks;
        self.light.has_work |= tasks > 0;
        self.light.worker().send(LightCmd::BlocksChanged(edits));
    }

    fn send_light(&mut self, cmd: LightCmd, tasks: usize, work: bool) {
        self.publish_light_edits();
        self.light.queued += tasks;
        self.light.has_work |= work;
        self.light.worker().send(cmd);
        if self.light.queued >= BATCH {
            self.report_light();
        }
    }

    fn report_light(&mut self) {
        let done = self.light.worker().answer(LightCmd::Report);
        self.light.queued %= BATCH;
        self.apply_light_done(done);
    }

    fn apply_light_done(&mut self, done: LightDone) {
        self.light.version += 1;
        self.light.has_work = done.has_work;
        for pos in done.forgotten {
            self.light.columns.remove(&pos);
            self.light.pending_sync.remove(&pos);
        }
        for (pos, status) in done.statuses {
            if self.light.status.contains_key(&pos) {
                self.light.status.insert(pos, status);
            }
        }
        for (pos, column) in done.columns {
            if !self.light.status.contains_key(&pos) {
                continue;
            }
            self.light.columns.insert(pos, column);
            self.light.pending_sync.insert(pos);
        }
        self.retry_light_sync();
        let (min_section, max_section) = (self.light.min_light_section, self.light.max_light_section);
        for event in done.events {
            match event {
                Event::Section(layer, [x, y, z], ready) => {
                    if ready
                        && (min_section..=max_section).contains(&y)
                        && self.chunk_map.is_ticking((x, z))
                        && neighborhood(x, z).all(|chunk| matches!(self.chunks.get(&chunk), Some(Slot::Loaded { .. })))
                    {
                        self.light.changes.section_changed(layer, (x, z), (y - min_section) as usize);
                    }
                }
                Event::Unsaved(pos) => self.mark_unsaved(pos),
                Event::Lit(pos) => self.chunk_map.light_finished(pos),
            }
        }
    }

    pub(super) fn retry_light_sync(&mut self) {
        let pending: Vec<(i32, i32)> = self.light.pending_sync.iter().copied().collect();
        for pos in pending {
            let Some(column) = self.light.columns.get(&pos).cloned() else {
                self.light.pending_sync.remove(&pos);
                continue;
            };
            let correct = self.light.light_correct(pos);
            if self.sync_column_from(pos, &column, correct) {
                self.light.pending_sync.remove(&pos);
            }
        }
    }

    pub fn update_light(&mut self) {
        if !self.light.has_light_work() {
            return;
        }
        self.publish_light_edits();
        let done = self.light.worker().answer(LightCmd::Flush);
        self.light.queued = 0;
        self.apply_light_done(done);
    }

    pub(super) fn light_column_now(&mut self, pos: (i32, i32)) {
        if self.light.columns.contains_key(&pos) {
            self.light.pending_sync.insert(pos);
            self.retry_light_sync();
            return;
        }
        let done = self.light.worker().answer(LightCmd::Column { pos });
        self.apply_light_done(done);
    }

    pub fn brightness(&self, layer: LightLayer, [x, y, z]: Pos) -> i32 {
        match self.light.columns.get(&(x >> 4, z >> 4)) {
            Some(column) => i32::from(column.light_value(layer, [x, y, z])),
            None => {
                if layer == LightLayer::Sky && self.light.has_sky_light {
                    FULL_SKY
                } else {
                    0
                }
            }
        }
    }

    pub fn raw_brightness(&self, pos: Pos, sky_dampen: i32) -> i32 {
        let light = &self.light;
        let (last, last_dampen, version, value) = light.last_brightness.get();
        if version == light.version && last == pos && last_dampen == sky_dampen {
            return value;
        }
        let [x, _, z] = pos;
        let value = match light.columns.get(&(x >> 4, z >> 4)) {
            Some(column) => column.raw_brightness(pos, sky_dampen),
            None => {
                if light.has_sky_light {
                    (FULL_SKY - sky_dampen).max(0)
                } else {
                    0
                }
            }
        };
        light.last_brightness.set((pos, sky_dampen, light.version, value));
        value
    }

    pub fn is_light_ticking(&self, x: i32, z: i32) -> bool {
        self.light.is_ticking(&self.chunks, &self.chunk_map, (x, z))
    }

    pub fn take_light_holders(&mut self) -> Vec<(i32, i32)> {
        self.light.changes.take_holders()
    }

    pub fn take_light_update(&mut self, chunk: (i32, i32), wanted: bool) -> Option<Vec<u8>> {
        let filters = self.light.changes.take_filters(chunk)?;
        wanted.then(|| {
            packet::light_update(
                self.light.column(chunk),
                self.light.min_light_section,
                self.light.light_section_count,
                chunk,
                &filters,
            )
        })
    }
}

pub(super) fn neighborhood(x: i32, z: i32) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz)))
}
