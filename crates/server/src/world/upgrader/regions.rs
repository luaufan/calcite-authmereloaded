use std::fs;
use std::path::{Path, PathBuf};

use calcite_anvil::{Compression, RegionFile};
use calcite_datafix::{CURRENT, data_version, upgrade_chunk, upgrade_entity_chunk, upgrade_poi_chunk};
use calcite_nbt::{Compound, Tag};
use calcite_world::{ChunkStorage, ReadFailure};

use super::UPGRADER_THREAD;
use super::progress::{Kind, Progress, Status};
use crate::log;
use crate::world::region_log::{log_external_write, log_header_problem, log_stream_problem};

const IO_THREAD: &str = log::IO_THREAD;
const RECREATED_PREFIX: &str = "new_";
const REGION_SIDE: i32 = 32;

pub struct Storage<'a> {
    pub kind: Kind,
    pub folder: PathBuf,
    pub dimension: &'a str,
    pub generator: &'a str,
    pub erase_cache: bool,
    pub recreate: bool,
}

pub struct FileToUpgrade {
    file: PathBuf,
    chunks: Vec<(i32, i32)>,
}

impl FileToUpgrade {
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }
}

pub fn files_to_upgrade(folder: &Path) -> Vec<FileToUpgrade> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut files = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let Some((region_x, region_z)) = region_position(&path) else { continue };
        let mut region = match RegionFile::open(&path, Compression::Deflate) {
            Ok((region, problems)) => {
                problems.iter().for_each(|problem| log_header_problem(UPGRADER_THREAD, &path, problem));
                region
            }
            Err(error) => {
                log::error_from(UPGRADER_THREAD, &format!("Failed to read chunks from region file {}\n{error}", path.display()));
                continue;
            }
        };
        let chunks: Vec<(i32, i32)> = (0..REGION_SIDE)
            .flat_map(|x| (0..REGION_SIDE).map(move |z| (x, z)))
            .filter(|&(x, z)| region.chunk_exists(x, z))
            .map(|(x, z)| (x + region_x * REGION_SIDE, z + region_z * REGION_SIDE))
            .collect();
        if let Err(error) = region.close() {
            log::error_from(UPGRADER_THREAD, &format!("Failed to read chunks from region file {}\n{error}", path.display()));
            continue;
        }
        if !chunks.is_empty() {
            files.push(FileToUpgrade { file: path, chunks });
        }
    }
    files
}

fn region_position(path: &Path) -> Option<(i32, i32)> {
    let name = path.file_name()?.to_str()?;
    let (x, z) = name.strip_prefix("r.")?.strip_suffix(".mca")?.split_once('.')?;
    Some((region_coordinate(x)?, region_coordinate(z)?))
}

fn region_coordinate(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub fn upgrade(storage: &Storage, files: Vec<FileToUpgrade>, progress: &Progress) {
    if files.is_empty() {
        return;
    }
    progress.update(|state| state.status = Status::Upgrading);
    let mut source = ChunkStorage::reporting(storage.folder.clone());
    let target_folder = recreated_folder(&storage.folder);
    let mut target = storage.recreate.then(|| ChunkStorage::new(target_folder.clone()));
    for file in files {
        let mut converted = true;
        for &pos in &file.chunks {
            if !converted {
                break;
            }
            converted = process(storage, &mut source, target.as_mut(), pos);
            progress.count(converted);
        }
        if storage.recreate {
            if converted {
                replace(&file.file, &target_folder);
            } else {
                log::error_from(UPGRADER_THREAD, &format!("Failed to convert region file {}", file.file.display()));
            }
        }
    }
    progress.update(|state| state.status = Status::Finished);
    close(&mut source);
    if let Some(mut target) = target {
        close(&mut target);
        if target_folder.exists()
            && let Err(error) = fs::remove_dir_all(&target_folder)
        {
            log::error_from(UPGRADER_THREAD, &format!("Error upgrading chunk\n{error}"));
        }
    }
}

fn process(storage: &Storage, source: &mut ChunkStorage, target: Option<&mut ChunkStorage>, (x, z): (i32, i32)) -> bool {
    let Some(upgraded) = upgraded_chunk(storage, source, x, z) else { return false };
    let written = upgraded.into_java_order();
    let output = target.unwrap_or(source);
    let stored = output.write(x, z, &written);
    for write in output.take_external_writes() {
        log_external_write(IO_THREAD, &write);
    }
    if let Err(error) = stored {
        log::error_from(UPGRADER_THREAD, &format!("Failed to store chunk [{x}, {z}]\n{error}"));
    }
    true
}

fn upgraded_chunk(storage: &Storage, source: &mut ChunkStorage, x: i32, z: i32) -> Option<Compound> {
    let read = source.read_checked(x, z);
    for (path, problem) in source.take_header_problems() {
        log_header_problem(IO_THREAD, &path, &problem);
    }
    if source.take_mixed_streams() {
        log::warn_from(IO_THREAD, "Chunk has both internal and external streams");
    }
    let chunk = match read {
        Ok(chunk) => chunk?,
        Err(ReadFailure::Stream(error)) => {
            log_stream_problem(IO_THREAD, (x, z), &error);
            return None;
        }
        Err(ReadFailure::Broken(error)) => {
            log::error_from(UPGRADER_THREAD, &format!("Error upgrading chunk [{x}, {z}]\n{error}"));
            return None;
        }
    };
    let version = data_version(&chunk, -1);
    let mut upgraded = fixed(storage, chunk);
    let changed = storage.kind == Kind::Chunks && modify_after_fix(storage.erase_cache, (x, z), &mut upgraded);
    (changed || version < CURRENT || storage.recreate).then_some(upgraded)
}

fn fixed(storage: &Storage, chunk: Compound) -> Compound {
    match storage.kind {
        Kind::Entities => upgrade_entity_chunk(chunk),
        Kind::Poi => upgrade_poi_chunk(chunk),
        Kind::Chunks => upgrade_chunk(chunk, storage.dimension, Some(storage.generator)),
    }
}

fn modify_after_fix(erase_cache: bool, (x, z): (i32, i32), chunk: &mut Compound) -> bool {
    let stored = (chunk.int("xPos").unwrap_or(0), chunk.int("zPos").unwrap_or(0));
    if stored != (x, z) {
        log::warn_from(UPGRADER_THREAD, &format!("Chunk [{x}, {z}] has invalid position [{}, {}]", stored.0, stored.1));
    }
    erase_cache && erase(chunk)
}

fn erase(chunk: &mut Compound) -> bool {
    let mut changed = chunk.remove("Heightmaps").is_some();
    changed |= chunk.remove("isLightOn").is_some();
    if let Some(Tag::List(sections)) = chunk.get_mut("sections") {
        for section in sections.iter_mut() {
            if let Tag::Compound(section) = section {
                changed |= section.remove("BlockLight").is_some();
                changed |= section.remove("SkyLight").is_some();
            }
        }
    }
    changed
}

fn recreated_folder(folder: &Path) -> PathBuf {
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    folder.with_file_name(format!("{RECREATED_PREFIX}{name}"))
}

fn replace(file: &Path, target_folder: &Path) {
    let Some(name) = file.file_name() else { return };
    let new_file = target_folder.join(name);
    if !new_file.exists() {
        log::error_from(UPGRADER_THREAD, &format!("Failed to replace an old region file. New file {} does not exist.", new_file.display()));
        return;
    }
    if let Err(error) = fs::remove_file(file).and_then(|()| fs::rename(&new_file, file)) {
        log::error_from(UPGRADER_THREAD, &format!("Failed to replace an old region file\n{error}"));
    }
}

fn close(storage: &mut ChunkStorage) {
    if let Err(error) = storage.close() {
        log::error_from(UPGRADER_THREAD, &format!("Error upgrading chunk\n{error}"));
    }
}
