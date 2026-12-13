use std::collections::HashMap;
use std::io;
use std::path::Path;

use calcite_datafix::schema::Ty;
use calcite_datafix::{upgrade_chunk_to, upgrade_typed};
use calcite_nbt::{Compound, Tag};
use calcite_world::ChunkStorage;

use super::super::region_log::log_region_reports;
use super::files::read_compressed;
use super::level_dat::read_level;
use super::progress::Progress;

const VERSION: i32 = 1493;
const RANGE: i32 = 8;
const CONCURRENCY: usize = 8;
const LEGACY_TO_CURRENT: [(&str, &str); 4] = [("Iglu", "Igloo"), ("TeDP", "Desert_Pyramid"), ("TeJP", "Jungle_Pyramid"), ("TeSH", "Swamp_Hut")];
const OVERWORLD: [&str; 5] = ["Monument", "Stronghold", "Mineshaft", "Temple", "Mansion"];
const NETHER: [&str; 1] = ["Fortress"];
const END: [&str; 1] = ["EndCity"];

#[derive(Default)]
struct LegacyData {
    starts: Vec<(String, Tag)>,
    indexes: Vec<(String, Vec<i64>)>,
}

impl LegacyData {
    fn add_start(&mut self, id: &str, start: Tag) {
        match self.starts.iter_mut().find(|(known, _)| known == id) {
            Some((_, existing)) => *existing = start,
            None => self.starts.push((id.to_owned(), start)),
        }
    }

    fn add_index(&mut self, id: &str, source: i64) {
        match self.indexes.iter_mut().find(|(known, _)| known == id) {
            Some((_, list)) => list.push(source),
            None => self.indexes.push((id.to_owned(), vec![source])),
        }
    }
}

struct Dimension {
    structures: &'static [&'static str],
    folder: &'static str,
    key: &'static str,
}

const DIMENSIONS: [Dimension; 3] = [
    Dimension { structures: &OVERWORLD, folder: "region", key: "minecraft:overworld" },
    Dimension { structures: &NETHER, folder: "DIM-1/region", key: "minecraft:the_nether" },
    Dimension { structures: &END, folder: "DIM1/region", key: "minecraft:the_end" },
];

fn pack(x: i32, z: i32) -> i64 {
    (i64::from(x) & 0xFFFF_FFFF) | ((i64::from(z) & 0xFFFF_FFFF) << 32)
}

pub fn store_legacy_structures(base: &Path, progress: &mut Progress) -> io::Result<()> {
    let Some(level) = read_level(base, VERSION)? else {
        progress.finish_operations(1);
        return Ok(());
    };
    let mut extracted = Vec::new();
    for dimension in &DIMENSIONS {
        let mut structures: HashMap<(i32, i32), LegacyData> = HashMap::new();
        for id in dimension.structures {
            if let Some(data) = read_structure_data(base, id)? {
                extract(&data, &mut structures);
            }
        }
        progress.add_operations(structures.len());
        extracted.push(structures);
    }
    for (dimension, structures) in DIMENSIONS.iter().zip(extracted) {
        let generator = if dimension.key == "minecraft:overworld" { overworld_generator(&level) } else { "minecraft:noise" };
        store(base, dimension, generator, structures, progress)?;
    }
    progress.finish_operations(1);
    Ok(())
}

fn overworld_generator(level: &Compound) -> &'static str {
    match level.string("generatorName").unwrap_or("buffet") {
        "flat" => "minecraft:flat",
        "debug_all_block_states" => "minecraft:debug",
        _ => "minecraft:noise",
    }
}

fn read_structure_data(base: &Path, id: &str) -> io::Result<Option<Compound>> {
    Ok(read_compressed(&base.join(format!("data/{id}.dat")))?.map(|root| {
        let fixed = upgrade_typed(Ty::SavedStructureFeatureIndices, root, -1, VERSION);
        fixed.compound("data").cloned().unwrap_or_default()
    }))
}

fn extract(data: &Compound, structures: &mut HashMap<(i32, i32), LegacyData>) {
    let Some(features) = data.compound("Features") else { return };
    for (_, value) in features.iter_java_order() {
        let Tag::Compound(value) = value else { continue };
        let mut value = value.clone();
        let chunk = (value.int("ChunkX").unwrap_or(0), value.int("ChunkZ").unwrap_or(0));
        let renamed = value
            .list("Children")
            .and_then(<[Tag]>::first)
            .and_then(|first| match first {
                Tag::Compound(first) => first.string("id"),
                _ => None,
            })
            .and_then(|id| LEGACY_TO_CURRENT.iter().find(|(from, _)| *from == id))
            .map(|(_, to)| *to);
        if let Some(renamed) = renamed {
            value.insert("id".to_owned(), Tag::String(renamed.to_owned()));
        }
        let Some(id) = value.string("id").map(str::to_owned) else { continue };
        structures.entry(chunk).or_default().add_start(&id, Tag::Compound(value));
        for x in chunk.0 - RANGE..=chunk.0 + RANGE {
            for z in chunk.1 - RANGE..=chunk.1 + RANGE {
                structures.entry((x, z)).or_default().add_index(&id, pack(chunk.0, chunk.1));
            }
        }
    }
}

fn store(base: &Path, dimension: &Dimension, generator: &str, structures: HashMap<(i32, i32), LegacyData>, progress: &mut Progress) -> io::Result<()> {
    let mut entries: Vec<((i32, i32), LegacyData)> = structures.into_iter().collect();
    entries.sort_by_key(|((x, z), _)| (pack(x >> 5, z >> 5), *x, *z));
    let mut storage = ChunkStorage::new(base.join(dimension.folder));
    let mut pending = 0;
    for ((x, z), legacy) in entries {
        let read = storage.read(x, z);
        log_region_reports(&mut storage);
        let Some(chunk) = read.map_err(io::Error::other)? else { continue };
        let mut chunk = upgrade_chunk_to(chunk, dimension.key, Some(generator), VERSION);
        apply(&mut chunk, legacy);
        let written = storage.write(x, z, &chunk.into_java_order());
        log_region_reports(&mut storage);
        written.map_err(io::Error::other)?;
        let finished = if pending >= CONCURRENCY { 1 } else { 0 };
        pending = (pending + 1).min(CONCURRENCY);
        progress.finish_operations(finished);
    }
    storage.close().map_err(io::Error::other)?;
    progress.finish_operations(pending);
    Ok(())
}

fn apply(chunk: &mut Compound, legacy: LegacyData) {
    let mut level = chunk.compound("Level").cloned().unwrap_or_default();
    let mut structure = level.compound("Structures").cloned().unwrap_or_default();
    let mut starts = structure.compound("Starts").cloned().unwrap_or_default();
    let mut references = structure.compound("References").cloned().unwrap_or_default();
    for (id, start) in legacy.starts {
        starts.insert(id, start);
    }
    for (id, indexes) in legacy.indexes {
        references.insert(id, Tag::LongArray(indexes));
    }
    structure.insert("Starts".to_owned(), Tag::Compound(starts));
    structure.insert("References".to_owned(), Tag::Compound(references));
    level.insert("Structures".to_owned(), Tag::Compound(structure));
    chunk.insert("Level".to_owned(), Tag::Compound(level));
}
