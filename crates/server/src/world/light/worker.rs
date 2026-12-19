use std::collections::VecDeque;
use std::mem;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};

use calcite_lighting::{ChunkSkyLightSources, ColumnLight, DataLayer, LevelLightEngine, LightChunkGetter, LightLayer};
use calcite_world::Container;

use super::generated::{LightEdits, forget};
use super::tasks::{BATCH, Task};
use super::view::LightBlocks;
use super::{Status, neighborhood};
use crate::world::pos_hash::{PosMap, PosSet};

#[derive(Default)]
pub(super) struct BlockEdits {
    pub(super) sections: PosMap<(i32, usize, i32), Option<Container>>,
    pub(super) checks: Vec<Check>,
}

pub(super) enum Check {
    Section([i32; 3], bool),
    Block([i32; 3]),
}

pub(super) enum LightCmd {
    Load {
        pos: (i32, i32),
        blocks: LightBlocks,
        sources: ChunkSkyLightSources,
        saved: Vec<(LightLayer, i32, DataLayer)>,
        lighted: bool,
        held: bool,
    },
    Returned {
        pos: (i32, i32),
        blocks: LightBlocks,
        sources: ChunkSkyLightSources,
        edits: LightEdits,
    },
    Step {
        pos: (i32, i32),
    },
    Settled {
        pos: (i32, i32),
    },
    BlocksChanged(BlockEdits),
    Forget {
        pos: (i32, i32),
    },
    Report,
    Column {
        pos: (i32, i32),
    },
    Flush,
    Shutdown,
}

pub(super) enum Event {
    Section(LightLayer, [i32; 3], bool),
    Unsaved((i32, i32)),
    Lit((i32, i32)),
}

pub(super) struct LightDone {
    pub(super) columns: Vec<((i32, i32), ColumnLight)>,
    pub(super) forgotten: Vec<(i32, i32)>,
    pub(super) events: Vec<Event>,
    pub(super) statuses: Vec<((i32, i32), Status)>,
    pub(super) has_work: bool,
}

pub(super) struct LightThread {
    tx: Sender<LightCmd>,
    rx: Receiver<LightDone>,
    handle: Option<JoinHandle<()>>,
}

impl LightThread {
    pub(super) fn start(min_y: i32, height: i32, has_skylight: bool) -> LightThread {
        let (cmd_tx, cmd_rx) = channel();
        let (done_tx, done_rx) = channel();
        let handle = thread::Builder::new()
            .name("Light-Worker".to_owned())
            .spawn(move || run_worker(min_y, height, has_skylight, cmd_rx, done_tx))
            .expect("failed to spawn light worker thread");
        LightThread { tx: cmd_tx, rx: done_rx, handle: Some(handle) }
    }

    pub(super) fn send(&self, cmd: LightCmd) {
        self.tx.send(cmd).expect("the light thread stopped");
    }

    pub(super) fn answer(&self, cmd: LightCmd) -> LightDone {
        self.send(cmd);
        self.rx.recv().expect("the light thread stopped")
    }
}

impl Drop for LightThread {
    fn drop(&mut self) {
        let _ = self.tx.send(LightCmd::Shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct WorkerChunks<'a> {
    blocks: &'a PosMap<(i32, i32), LightBlocks>,
    sources: &'a PosMap<(i32, i32), ChunkSkyLightSources>,
}

impl LightChunkGetter for WorkerChunks<'_> {
    type Blocks<'b>
        = &'b LightBlocks
    where
        Self: 'b;

    fn blocks(&self, x: i32, z: i32) -> Option<&LightBlocks> {
        self.blocks.get(&(x, z))
    }

    fn sky_sources(&self, x: i32, z: i32) -> Option<&ChunkSkyLightSources> {
        self.sources.get(&(x, z))
    }
}

struct WorkerState {
    engine: LevelLightEngine,
    blocks: PosMap<(i32, i32), LightBlocks>,
    sources: PosMap<(i32, i32), ChunkSkyLightSources>,
    status: PosMap<(i32, i32), Status>,
    held: PosSet<(i32, i32)>,
    tasks: VecDeque<Task>,
    initialized: Vec<(i32, i32)>,
    dirty_cols: PosSet<(i32, i32)>,
    forgotten: Vec<(i32, i32)>,
    events: Vec<Event>,
    statuses: Vec<((i32, i32), Status)>,
}

impl WorkerState {
    fn new(min_y: i32, height: i32, has_skylight: bool) -> WorkerState {
        WorkerState {
            engine: LevelLightEngine::new(min_y, height, has_skylight),
            blocks: Default::default(),
            sources: Default::default(),
            status: Default::default(),
            held: Default::default(),
            tasks: VecDeque::new(),
            initialized: Vec::new(),
            dirty_cols: Default::default(),
            forgotten: Vec::new(),
            events: Vec::new(),
            statuses: Vec::new(),
        }
    }

    fn is_initialized(&self, chunk: (i32, i32)) -> bool {
        !matches!(self.status.get(&chunk), None | Some(Status::Initializing(_)))
    }

    fn neighbors_lit(&self, (x, z): (i32, i32)) -> bool {
        neighborhood(x, z).all(|chunk| matches!(self.status.get(&chunk), Some(Status::Initialized(_) | Status::Lit)))
    }

    fn set_status(&mut self, pos: (i32, i32), status: Status) {
        self.status.insert(pos, status);
        self.statuses.push((pos, status));
    }

    fn push(&mut self, task: Task) {
        self.tasks.push_back(task);
        if self.tasks.len() >= BATCH {
            self.run_batch();
        }
    }

    fn handle(&mut self, cmd: LightCmd) {
        match cmd {
            LightCmd::Load { pos, blocks, sources, saved, lighted, held } => {
                self.blocks.insert(pos, blocks);
                self.sources.insert(pos, sources);
                if held {
                    self.held.insert(pos);
                }
                if !saved.is_empty() {
                    self.push(Task::RetainData(pos, true));
                    for (layer, section_y, data) in saved {
                        self.push(Task::QueueData(layer, [pos.0, section_y, pos.1], data));
                    }
                }
                self.set_status(pos, Status::Initializing(lighted));
                self.push(Task::InitializeLight(pos));
                self.push(Task::FinishInitialize(pos, lighted));
            }
            LightCmd::Returned { pos, blocks, sources, edits } => {
                if !self.status.contains_key(&pos) {
                    return;
                }
                self.blocks.insert(pos, blocks);
                self.sources.insert(pos, sources);
                for (section, empty) in edits.sections {
                    self.push(Task::SectionStatus(section, empty));
                }
                for block in edits.blocks {
                    self.push(Task::CheckBlock(block));
                }
                self.initialized.push(pos);
            }
            LightCmd::Step { pos } => {
                self.held.remove(&pos);
                self.initialized.push(pos);
            }
            LightCmd::Settled { pos } => {
                if self.is_initialized(pos) {
                    self.initialized.push(pos);
                }
            }
            LightCmd::BlocksChanged(edits) => {
                for ((x, index, z), section) in edits.sections {
                    if let Some(blocks) = self.blocks.get_mut(&(x, z)) {
                        blocks.set_section(index, section);
                    }
                }
                for check in edits.checks {
                    match check {
                        Check::Section(pos, empty) => self.push(Task::SectionStatus(pos, empty)),
                        Check::Block(pos) => {
                            let chunk = (pos[0] >> 4, pos[2] >> 4);
                            if let (Some(blocks), Some(sources)) = (self.blocks.get(&chunk), self.sources.get_mut(&chunk)) {
                                sources.update(&blocks, pos[0] & 15, pos[1], pos[2] & 15);
                            }
                            self.push(Task::CheckBlock(pos));
                        }
                    }
                }
            }
            LightCmd::Forget { pos } => {
                self.held.remove(&pos);
                self.blocks.remove(&pos);
                self.sources.remove(&pos);
                self.dirty_cols.remove(&pos);
                if self.status.remove(&pos).is_some() {
                    self.push(Task::Forget(pos));
                }
            }
            LightCmd::Report | LightCmd::Column { .. } | LightCmd::Flush | LightCmd::Shutdown => {}
        }
    }

    fn run_batch(&mut self) {
        let count = self.tasks.len().min(BATCH);
        let batch: Vec<Task> = self.tasks.drain(..count).collect();
        let getter = WorkerChunks { blocks: &self.blocks, sources: &self.sources };
        let mut post_updates = Vec::new();
        for task in batch {
            match task {
                Task::CheckBlock([x, y, z]) => self.engine.check_block(x, y, z),
                Task::SectionStatus([x, y, z], empty) => {
                    self.engine.update_section_status(x, y, z, empty);
                    for (nx, nz) in neighborhood(x, z) {
                        self.dirty_cols.insert((nx, nz));
                    }
                }
                Task::QueueData(layer, [x, y, z], data) => {
                    self.engine.queue_section_data(layer, x, y, z, Some(data));
                    self.dirty_cols.insert((x, z));
                }
                Task::RetainData((x, z), retain) => self.engine.retain_data(x, z, retain),
                Task::InitializeLight((x, z)) => {
                    if let Some(blocks) = getter.blocks(x, z) {
                        self.engine.initialize_light_sections(x, z, &blocks);
                    }
                    for chunk in neighborhood(x, z) {
                        self.dirty_cols.insert(chunk);
                    }
                }
                Task::LightChunk((x, z), lighted) => {
                    self.engine.light_chunk(&getter, x, z, lighted);
                    self.dirty_cols.insert((x, z));
                }
                Task::Forget((x, z)) => {
                    forget(&mut self.engine, &getter, x, z);
                    self.forgotten.push((x, z));
                }
                Task::FinishInitialize(..) | Task::FinishLightChunk(_) => post_updates.push(task),
            }
        }
        self.engine.run_light_updates(&getter);
        let mut touched = Vec::new();
        for layer in [LightLayer::Block, LightLayer::Sky] {
            for [x, y, z] in self.engine.take_light_updates(layer) {
                self.dirty_cols.insert((x, z));
                if !matches!(self.status.get(&(x, z)), None | Some(Status::Initializing(_))) {
                    touched.push((x, z));
                }
                let ready = self.neighbors_lit((x, z));
                self.events.push(Event::Section(layer, [x, y, z], ready));
            }
        }
        let mut lit = Vec::new();
        for task in post_updates {
            match task {
                Task::FinishInitialize((x, z), lighted) => {
                    self.engine.finish_initialize_light(&WorkerChunks { blocks: &self.blocks, sources: &self.sources }, x, z, lighted);
                    if !self.status.contains_key(&(x, z)) {
                        continue;
                    }
                    self.set_status((x, z), Status::Initialized(lighted));
                    self.initialized.push((x, z));
                    self.dirty_cols.insert((x, z));
                }
                Task::FinishLightChunk((x, z)) => {
                    if !self.status.contains_key(&(x, z)) {
                        continue;
                    }
                    self.set_status((x, z), Status::Lit);
                    lit.push((x, z));
                    self.dirty_cols.insert((x, z));
                }
                _ => {}
            }
        }
        self.events.extend(touched.into_iter().map(Event::Unsaved));
        self.events.extend(lit.into_iter().map(Event::Lit));
    }

    fn schedule_light_chunks(&mut self) -> bool {
        let mut scheduled = false;
        for (center_x, center_z) in mem::take(&mut self.initialized) {
            for (x, z) in neighborhood(center_x, center_z) {
                let Some(&Status::Initialized(lighted)) = self.status.get(&(x, z)) else {
                    continue;
                };
                if self.held.contains(&(x, z))
                    || !neighborhood(x, z).all(|chunk| self.is_initialized(chunk) && self.blocks.contains_key(&chunk))
                {
                    continue;
                }
                self.set_status((x, z), Status::Lighting);
                self.events.push(Event::Unsaved((x, z)));
                self.push(Task::LightChunk((x, z), lighted));
                self.push(Task::FinishLightChunk((x, z)));
                scheduled = true;
            }
        }
        scheduled
    }

    fn update_light(&mut self) {
        loop {
            while !self.tasks.is_empty() || self.engine.has_light_work() {
                self.run_batch();
            }
            if !self.schedule_light_chunks() {
                break;
            }
        }
    }

    fn has_work(&self) -> bool {
        !self.tasks.is_empty() || self.engine.has_light_work() || !self.initialized.is_empty()
    }

    fn report(&mut self) -> LightDone {
        let dirty = mem::take(&mut self.dirty_cols);
        let mut columns = Vec::with_capacity(dirty.len());
        for pos in dirty {
            if self.status.contains_key(&pos) {
                columns.push((pos, self.engine.column_light(pos.0, pos.1)));
            }
        }
        LightDone {
            columns,
            forgotten: mem::take(&mut self.forgotten),
            events: mem::take(&mut self.events),
            statuses: mem::take(&mut self.statuses),
            has_work: self.has_work(),
        }
    }
}

fn run_worker(min_y: i32, height: i32, has_skylight: bool, rx: Receiver<LightCmd>, tx: Sender<LightDone>) {
    let mut worker = WorkerState::new(min_y, height, has_skylight);
    while let Ok(cmd) = rx.recv() {
        match cmd {
            LightCmd::Shutdown => break,
            LightCmd::Report => {
                if tx.send(worker.report()).is_err() {
                    break;
                }
            }
            LightCmd::Column { pos } => {
                worker.dirty_cols.insert(pos);
                if tx.send(worker.report()).is_err() {
                    break;
                }
            }
            LightCmd::Flush => {
                worker.update_light();
                if tx.send(worker.report()).is_err() {
                    break;
                }
            }
            cmd => worker.handle(cmd),
        }
    }
}
