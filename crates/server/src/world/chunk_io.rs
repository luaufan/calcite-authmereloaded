use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calcite_data::DimensionType;
use calcite_nbt::Compound;
use calcite_world::{Chunk, ChunkStorage, ReadFailure, SavedParts, serialize};

use super::chunk_report::{ChunkReporter, Storage};
use super::held_saves::HeldSaves;
use super::loader::{Read, Request};
use super::region_log::{log_region_reports, log_stream_problem};
use super::save_pacing::{Next, Pacing};
use super::scheduled::PackedTicks;
use super::workers::{Dispatch, Work};
use super::proto::{Proto, serialize_proto};
use crate::log::{self, IO_THREAD};
use crate::performance::{self, Area, Performance};
use crate::nbt_strings;

pub enum Payload {
    Full { chunk: Arc<Chunk>, parts: FullParts },
    Proto(Box<Proto>, Compound),
}

pub struct FullParts {
    pub block_entities: Vec<Compound>,
    pub ticks: PackedTicks,
    pub structures: Compound,
    pub worldgen_heightmaps: [Option<Vec<u64>>; 2],
    pub inhabited_time: i64,
}

impl FullParts {
    fn encoded(self) -> SavedParts {
        let (block_ticks, fluid_ticks) = self.ticks.encoded();
        SavedParts {
            block_entities: self.block_entities,
            block_ticks,
            fluid_ticks,
            structures: self.structures,
            worldgen_heightmaps: self.worldgen_heightmaps,
            noise_biomes: None,
            inhabited_time: self.inhabited_time,
        }
    }
}

pub struct SaveJob {
    pub level: usize,
    pub pos: (i32, i32),
    pub payload: Payload,
    pub game_time: i64,
}

pub struct EntityRead {
    pub level: usize,
    pub pos: (i32, i32),
    pub nbt: Result<Option<Compound>, String>,
}

enum Message {
    Read(Request),
    Save(SaveJob),
    SaveLater(SaveJob),
    SaveHeld(usize, (i32, i32)),
    ReadEntities(usize, (i32, i32)),
    SaveEntities(usize, (i32, i32), Option<Compound>),
    Flush(Sender<()>),
    Scan(usize, (i32, i32), Sender<Scanned>),
    Stop,
}

pub type Scanned = Result<Option<Compound>, String>;

#[derive(Clone)]
pub struct IoHandle(Sender<Message>);

impl IoHandle {
    pub fn read(&self, request: Request) {
        let _ = self.0.send(Message::Read(request));
    }

    pub fn scan(&self, level: usize, pos: (i32, i32)) -> Scanned {
        let (reply, answer) = channel();
        self.0.send(Message::Scan(level, pos, reply)).map_err(|_| "the chunk IO thread has stopped".to_owned())?;
        answer.recv().map_err(|_| "the chunk IO thread has stopped".to_owned())?
    }
}

pub struct LevelFiles {
    pub regions: PathBuf,
    pub entities: PathBuf,
    pub dimension_type: &'static DimensionType,
    pub reporter: ChunkReporter,
}

pub struct ChunkIo {
    jobs: Option<Sender<Message>>,
    entity_reads: Receiver<EntityRead>,
    thread: Option<JoinHandle<()>>,
}

impl ChunkIo {
    pub fn start(levels: Vec<LevelFiles>, reads: Dispatch, performance: Arc<Performance>) -> std::io::Result<ChunkIo> {
        let (jobs, waiting) = channel();
        let (entities, entity_reads) = channel();
        let thread = thread::Builder::new()
            .name("Chunk IO".to_owned())
            .spawn(move || work(&waiting, &levels, (&reads, &entities), &performance))?;
        Ok(ChunkIo {
            jobs: Some(jobs),
            entity_reads,
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> Option<IoHandle> {
        self.jobs.clone().map(IoHandle)
    }

    pub fn save(&self, job: SaveJob) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::Save(job));
        }
    }

    pub fn save_later(&self, job: SaveJob) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::SaveLater(job));
        }
    }

    pub fn save_held(&self, level: usize, pos: (i32, i32)) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::SaveHeld(level, pos));
        }
    }

    pub fn read_entities(&self, level: usize, pos: (i32, i32)) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::ReadEntities(level, pos));
        }
    }

    pub fn save_entities(&self, level: usize, pos: (i32, i32), tag: Option<Compound>) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Message::SaveEntities(level, pos, tag));
        }
    }

    pub fn entity_reads(&self) -> impl Iterator<Item = EntityRead> + '_ {
        self.entity_reads.try_iter()
    }

    pub fn next_entity_read(&self, timeout: Duration) -> Option<EntityRead> {
        self.entity_reads.recv_timeout(timeout).ok()
    }

    pub fn flush(&self) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        let (done, finished) = channel();
        if jobs.send(Message::Flush(done)).is_ok() {
            let _ = finished.recv();
        }
    }

    pub fn close(&mut self) {
        if let Some(jobs) = self.jobs.take() {
            let _ = jobs.send(Message::Stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(waiting: &Receiver<Message>, levels: &[LevelFiles], (reads, entity_reads): (&Dispatch, &Sender<EntityRead>), performance: &Performance) {
    let mut io = Io { levels, reads, entity_reads, performance, storages: HashMap::new(), entity_storages: HashMap::new() };
    let mut pacing = Pacing::new();
    let mut held = HeldSaves::default();
    loop {
        let next = match pacing.next(waiting, held.next_due(), calcite_allocator::release_thread_frees) {
            Next::Due => match held.take_due() {
                Some(job) => Next::Received(Message::Save(job)),
                None => continue,
            },
            Next::Received(Message::SaveLater(job)) => {
                held.hold(job);
                continue;
            }
            Next::Received(Message::SaveHeld(level, pos)) => match held.take((level, pos)) {
                Some(job) => Next::Received(Message::Save(job)),
                None => continue,
            },
            next => next,
        };
        match next {
            Next::Due => {}
            Next::Closed => {
                for message in pacing.take_all().into_iter().chain(held.take_all().into_iter().map(Message::Save)) {
                    io.handle(message);
                }
                break;
            }
            Next::Deferred(message) => io.write_paced(message, &mut pacing, performance),
            Next::Received(message) if message.writes() => {
                if let Message::Save(job) = &message {
                    held.take((job.level, job.pos));
                }
                if pacing.resting() {
                    pacing.defer(message);
                } else {
                    io.write_paced(message, &mut pacing, performance);
                }
            }
            Next::Received(message) => {
                for pending in pacing.take_matching(|pending| message.waits_for(pending)) {
                    io.handle(pending);
                }
                for job in message.awaited(&mut held) {
                    io.handle(Message::Save(job));
                }
                if !io.handle(message) {
                    break;
                }
            }
        }
    }
    io.close();
}

impl Message {
    fn writes(&self) -> bool {
        matches!(self, Message::Save(_) | Message::SaveEntities(..))
    }

    fn waits_for(&self, pending: &Message) -> bool {
        match (self, pending) {
            (Message::Flush(_) | Message::Stop, _) => true,
            (Message::Read(request), Message::Save(job)) => job.level == request.level && job.pos == (request.x, request.z),
            (Message::Scan(level, pos, _), Message::Save(job)) => job.level == *level && job.pos == *pos,
            (Message::ReadEntities(level, pos), Message::SaveEntities(saved, at, _)) => saved == level && at == pos,
            _ => false,
        }
    }
}

impl Message {
    fn awaited(&self, held: &mut HeldSaves) -> Vec<SaveJob> {
        match self {
            Message::Flush(_) | Message::Stop => held.take_all(),
            Message::Read(request) => held.take((request.level, (request.x, request.z))).into_iter().collect(),
            Message::Scan(level, pos, _) => held.take((*level, *pos)).into_iter().collect(),
            _ => Vec::new(),
        }
    }
}

struct Io<'a> {
    levels: &'a [LevelFiles],
    reads: &'a Dispatch,
    entity_reads: &'a Sender<EntityRead>,
    performance: &'a Performance,
    storages: HashMap<usize, ChunkStorage>,
    entity_storages: HashMap<usize, ChunkStorage>,
}

impl Io<'_> {
    fn write_paced(&mut self, message: Message, pacing: &mut Pacing<Message>, performance: &Performance) {
        let started = Instant::now();
        self.handle(message);
        pacing.rest(performance::rest_after(started.elapsed(), performance.share(Area::Saving)));
    }

    fn handle(&mut self, message: Message) -> bool {
        let levels = self.levels;
        match message {
            Message::Read(request) => {
                let files = &levels[request.level];
                let storage = self.storages.entry(request.level).or_insert_with(|| ChunkStorage::reporting(files.regions.clone()));
                let nbt = loaded(storage, (request.x, request.z));
                self.reads.send(Work::Parse(Read { request, nbt }));
            }
            Message::Save(job) | Message::SaveLater(job) => {
                let LevelFiles { regions, dimension_type, reporter, .. } = &levels[job.level];
                let level = self.performance.deflate_level();
                let storage = self.storages.entry(job.level).or_insert_with(|| ChunkStorage::reporting(regions.clone()));
                storage.set_deflate_level(level);
                let (x, z) = job.pos;
                let tag = match job.payload {
                    Payload::Full { chunk, parts } => serialize(&chunk, dimension_type, parts.encoded(), job.game_time),
                    Payload::Proto(proto, structures) => serialize_proto(&proto, structures, dimension_type, job.game_time),
                };
                let written = storage.write(x, z, &tag);
                log_region_reports(storage);
                if let Err(error) = written {
                    log::error_from(IO_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
                    reporter.save_failed(IO_THREAD, Storage::Chunk, (x, z), &error);
                }
                nbt_strings::report_from_io(&storage.take_oversized());
            }
            Message::ReadEntities(level, (x, z)) => {
                let storage = self.entity_storages.entry(level).or_insert_with(|| ChunkStorage::reporting(levels[level].entities.clone()));
                let _ = self.entity_reads.send(EntityRead { level, pos: (x, z), nbt: loaded(storage, (x, z)) });
            }
            Message::SaveEntities(level, (x, z), tag) => {
                let deflate_level = self.performance.deflate_level();
                let storage = self.entity_storages.entry(level).or_insert_with(|| ChunkStorage::reporting(levels[level].entities.clone()));
                storage.set_deflate_level(deflate_level);
                let written = match tag {
                    Some(tag) => storage.write(x, z, &tag),
                    None => storage.clear(x, z),
                };
                log_region_reports(storage);
                nbt_strings::report_from_io(&storage.take_oversized());
                if let Err(error) = written {
                    log::error_from(IO_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
                    log::error_from(IO_THREAD, &format!("Failed to store entity chunk [{x}, {z}]\n{error}"));
                    levels[level].reporter.save_failed(IO_THREAD, Storage::Entities, (x, z), &error);
                }
            }
            Message::Flush(done) => {
                let _ = done.send(());
            }
            Message::Scan(level, (x, z), reply) => {
                let storage = self.storages.entry(level).or_insert_with(|| ChunkStorage::reporting(levels[level].regions.clone()));
                let _ = reply.send(read(storage, (x, z)));
            }
            Message::SaveHeld(..) => {}
            Message::Stop => return false,
        }
        true
    }

    fn close(&mut self) {
        for storage in self.storages.values_mut().chain(self.entity_storages.values_mut()) {
            log_region_reports(storage);
            if let Err(error) = storage.close() {
                log::error(&format!("Failed to close a region file\n{error}"));
            }
        }
    }
}

fn loaded(storage: &mut ChunkStorage, (x, z): (i32, i32)) -> Result<Option<Compound>, String> {
    let nbt = read(storage, (x, z));
    if let Err(error) = &nbt {
        log::warn_from(IO_THREAD, &format!("Failed to read chunk [{x}, {z}]\n{error}"));
    }
    nbt
}

fn read(storage: &mut ChunkStorage, pos: (i32, i32)) -> Result<Option<Compound>, String> {
    let read = storage.read_checked(pos.0, pos.1);
    log_region_reports(storage);
    if storage.take_mixed_streams() {
        log::warn_from(IO_THREAD, "Chunk has both internal and external streams");
    }
    match read {
        Ok(chunk) => Ok(chunk),
        Err(ReadFailure::Stream(error)) => {
            log_stream_problem(IO_THREAD, pos, &error);
            Ok(None)
        }
        Err(ReadFailure::Broken(error)) => Err(error),
    }
}
