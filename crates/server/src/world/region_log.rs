use std::path::Path;

use calcite_anvil::{ExternalWrite, HeaderProblem, RegionError};
use calcite_world::ChunkStorage;

use crate::log::{self, IO_THREAD};

pub fn log_external_write(thread: &str, write: &ExternalWrite) {
    let ExternalWrite { x, z, bytes, path } = write;
    log::warn_from(thread, &format!("Saving oversized chunk [{x}, {z}] ({bytes} bytes) to external file {}", path.display()));
}

pub fn log_header_problem(thread: &str, path: &Path, problem: &HeaderProblem) {
    let path = path.display();
    let message = match problem {
        HeaderProblem::TruncatedHeader { bytes } => format!("Region file {path} has truncated header: {bytes}"),
        HeaderProblem::OverlapsHeader { index, sector } => {
            format!("Region file {path} has invalid sector at index: {index}; sector {sector} overlaps with header")
        }
        HeaderProblem::ZeroSize { index } => format!("Region file {path} has an invalid sector at index: {index}; size has to be > 0"),
        HeaderProblem::OutOfBounds { index, sector } => {
            format!("Region file {path} has an invalid sector at index: {index}; sector {sector} is out of bounds")
        }
    };
    log::warn_from(thread, &message);
}

pub fn log_stream_problem(thread: &str, (x, z): (i32, i32), error: &RegionError) {
    let pos = format!("[{x}, {z}]");
    match error {
        RegionError::Io(error) => log::error_from(thread, &error.to_string()),
        RegionError::TruncatedChunkHeader { expected, read } => {
            log::error_from(thread, &format!("Chunk {pos} header is truncated: expected {expected} but read {read}"));
        }
        RegionError::MissingStream => log::warn_from(thread, &format!("Chunk {pos} is allocated, but stream is missing")),
        RegionError::TruncatedStream { declared, available } => {
            log::error_from(thread, &format!("Chunk {pos} stream is truncated: expected {declared} but read {available}"));
        }
        RegionError::NegativeLength(length) => log::error_from(thread, &format!("Declared size {length} of chunk {pos} is negative")),
        RegionError::UnknownCompression(id) => {
            log::error_from(thread, &format!("Chunk {pos} has invalid chunk stream version {}", *id as i8));
        }
        RegionError::CustomCompression(name) => match calcite_data::identifier::parse(name) {
            Some(id) => log::error_from(thread, &format!("Unrecognized custom compression {id}")),
            None => log::error_from(thread, &format!("Invalid custom compression id {name}")),
        },
        RegionError::MissingExternalFile(path) => log::error_from(thread, &format!("External chunk path {} is not file", path.display())),
    }
}

pub fn log_region_reports(storage: &mut ChunkStorage) {
    for (path, problem) in storage.take_header_problems() {
        log_header_problem(IO_THREAD, &path, &problem);
    }
    for write in storage.take_external_writes() {
        log_external_write(IO_THREAD, &write);
    }
}
