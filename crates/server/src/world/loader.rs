use std::sync::Arc;

use calcite_data::DimensionType;
use calcite_nbt::{Compound, Tag};
use calcite_structures::{Problem, References, StructureStart, load_structures};
use calcite_world::{Chunk, Loaded, Recoverable, STATUS, parse};
use calcite_worldgen::blending::Packed;

use super::chunk_map::ChunkStatus;
use super::chunk_report::{ChunkReporter, Storage};
use super::proto::{Heightmap, Proto};
use crate::log::{self, IO_THREAD, SERVER_THREAD};

const MISSING_VALUE: &str = "java.util.NoSuchElementException";

pub struct Request {
    pub level: usize,
    pub x: i32,
    pub z: i32,
}

pub struct Read {
    pub request: Request,
    pub nbt: Result<Option<Compound>, String>,
}

pub enum Outcome {
    Loaded(Arc<Chunk>),
    Partial(Box<Proto>),
    Absent,
}

pub struct Source {
    pub dimension_type: &'static DimensionType,
    pub dimension: String,
    pub generator: String,
    pub reporter: ChunkReporter,
}

pub struct Finished {
    pub level: usize,
    pub x: i32,
    pub z: i32,
    pub outcome: Outcome,
    pub structures: (Vec<StructureStart>, References),
}

pub fn finish(read: Read, source: &Source, seed: i64) -> Finished {
    let Request { level, x, z } = read.request;
    let nbt = read.nbt.map(|nbt| nbt.map(|nbt| calcite_datafix::upgrade_chunk(nbt, &source.dimension, Some(&source.generator))));
    let structures = match &nbt {
        Ok(Some(nbt)) => nbt.compound("structures").map(|saved| read_structures(saved, [x, z], seed)),
        _ => None,
    };
    let outcome = load(nbt, source, x, z);
    Finished {
        level,
        x,
        z,
        outcome,
        structures: structures.unwrap_or_default(),
    }
}

pub fn read_structures(saved: &Compound, chunk: [i32; 2], seed: i64) -> (Vec<StructureStart>, References) {
    let mut problems = Vec::new();
    let structures = load_structures(saved, chunk, seed, &mut problems);
    for problem in problems {
        match problem {
            Problem::Error(message) => log::error(&message),
            Problem::Warning(message) => log::warn(&message),
        }
    }
    structures
}

fn resave_blending(chunk: &mut Chunk) {
    chunk.kept.blending_data = chunk.kept.blending_data.as_ref().and_then(Packed::resaved);
}

fn load(nbt: Result<Option<Compound>, String>, source: &Source, x: i32, z: i32) -> Outcome {
    let dimension_type = source.dimension_type;
    let nbt = match nbt {
        Ok(Some(nbt)) => nbt,
        Ok(None) => return Outcome::Absent,
        Err(error) => {
            source.reporter.load_failed(SERVER_THREAD, Storage::Chunk, (x, z), &error);
            return Outcome::Absent;
        }
    };
    let Some(status) = nbt.string(STATUS).filter(|status| !status.is_empty()) else {
        log::error(&format!("Chunk file at [{x}, {z}] is missing level data, skipping"));
        return Outcome::Absent;
    };
    let status = ChunkStatus::read(status).unwrap_or(ChunkStatus::Empty);
    let stored = (nbt.int("xPos").unwrap_or(0), nbt.int("zPos").unwrap_or(0));
    if stored != (x, z) {
        log::error(&format!("Chunk file at [{x}, {z}] is in the wrong location; relocating. (Expected [{x}, {z}], got [{}, {}])", stored.0, stored.1));
        source.reporter.misplaced(SERVER_THREAD, Storage::Chunk, (x, z), stored);
    }
    let mut recoverable = Recoverable::default();
    let loaded = match status {
        ChunkStatus::Full => match parse(&nbt, x, z, dimension_type, &mut recoverable) {
            Loaded::Full(mut chunk) => {
                prime_missing_heightmaps(&mut chunk, &nbt);
                resave_blending(&mut chunk);
                Ok(Outcome::Loaded(Arc::from(chunk)))
            }
            Loaded::NotFull => Err("the chunk is not full".to_owned()),
            Loaded::Failed(error) => Err(error),
        },
        _ => Proto::read(&nbt, (x, z), status, dimension_type, &mut recoverable)
            .map(|mut proto| {
                resave_blending(&mut proto.chunk);
                Outcome::Partial(Box::new(proto))
            }),
    };
    for message in recoverable.0 {
        log::error(&message);
    }
    loaded.unwrap_or_else(|error| {
        source.reporter.load_failed(SERVER_THREAD, Storage::Chunk, (x, z), &error);
        Outcome::Absent
    })
}

fn prime_missing_heightmaps(chunk: &mut Chunk, nbt: &Compound) {
    let saved = nbt.compound("Heightmaps");
    for &kind in Heightmap::after(ChunkStatus::Full) {
        let Some(final_kind) = kind.final_kind() else {
            continue;
        };
        let stored = saved.and_then(|saved| saved.long_array(kind.key()));
        if stored.is_none_or(|longs| longs.len() != chunk.heightmap(final_kind).len()) {
            chunk.heightmaps[final_kind as usize] = kind.prime(chunk).into();
        }
    }
}

pub(super) fn load_entities(nbt: Result<Option<Compound>, String>, x: i32, z: i32, reporter: &ChunkReporter) -> Option<Vec<Compound>> {
    let nbt = match nbt {
        Ok(nbt) => {
            let nbt = nbt?;
            check_entity_position(&nbt, (x, z), reporter);
            calcite_datafix::upgrade_entity_chunk(nbt)
        }
        Err(error) => {
            log::error_from(IO_THREAD, &format!("Failed to load entity chunk [{x}, {z}]\n{error}"));
            reporter.load_failed(IO_THREAD, Storage::Entities, (x, z), &error);
            return None;
        }
    };
    let entities = match nbt.get("Entities") {
        Some(Tag::List(entities)) => entities
            .iter()
            .filter_map(|entity| match entity {
                Tag::Compound(entity) => Some(entity.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(entities)
}

fn check_entity_position(nbt: &Compound, (x, z): (i32, i32), reporter: &ChunkReporter) {
    match nbt.int_array("Position") {
        Some(&[stored_x, stored_z]) if (stored_x, stored_z) != (x, z) => {
            log::error(&format!("Chunk file at [{x}, {z}] is in the wrong location. (Expected [{x}, {z}], got [{stored_x}, {stored_z}])"));
            reporter.misplaced(SERVER_THREAD, Storage::Entities, (x, z), (stored_x, stored_z));
        }
        Some(&[_, _]) => {}
        _ => {
            let exception = format!("{MISSING_VALUE}: No value present");
            log::warn(&format!("Failed to parse chunk [{x}, {z}] position info\n{exception}"));
            reporter.load_failed(SERVER_THREAD, Storage::Entities, (x, z), &exception);
        }
    }
}
