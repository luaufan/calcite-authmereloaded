use std::fs;
use std::io::Read;
use std::path::Path;

use calcite_data::Stored;
use flate2::read::DeflateDecoder;

const ZIP_EXCEPTION: &str = "java.util.zip.ZipException";
const IO_EXCEPTION: &str = "java.io.IOException";
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_END_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const LOCAL_HEADER: usize = 30;
const CENTRAL_HEADER: usize = 46;
const END_HEADER: usize = 22;
const ZIP64_END_HEADER: usize = 56;
const ZIP64_LOCATOR_HEADER: usize = 20;
const MAX_COMMENT: usize = 0xFFFF;
const MAX_HEADER: usize = 0xFFFF;
const MAX_CENTRAL_SIZE: i64 = i32::MAX as i64 - 8;
const ZIP64_MAGIC: i64 = 0xFFFF_FFFF;
const ZIP64_MAGIC_COUNT: i64 = 0xFFFF;
const ZIP64_EXTRA: u16 = 0x0001;
const LONG_BYTES: usize = 8;
const INT_BYTES: usize = 4;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const ENCRYPTED: u16 = 1;
const DIRECTORY_END: char = '/';

pub struct ZipEntry {
    pub name: String,
    method: u16,
    compressed: usize,
    local_header: usize,
}

impl ZipEntry {
    pub fn is_directory(&self) -> bool {
        self.name.ends_with(DIRECTORY_END)
    }
}

pub struct ZipArchive {
    bytes: Vec<u8>,
    entries: Vec<ZipEntry>,
}

struct End {
    position: i64,
    central_size: i64,
    central_offset: i64,
    total: i64,
}

impl ZipArchive {
    pub fn open(path: &Path) -> Result<ZipArchive, String> {
        let bytes = fs::read(path).map_err(|error| format!("{IO_EXCEPTION}: {error}"))?;
        ZipArchive::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<ZipArchive, String> {
        if bytes.is_empty() {
            return Err(zip_error("zip file is empty"));
        }
        let end = find_end(&bytes).ok_or_else(|| zip_error("zip END header not found"))?;
        if end.position == 0 {
            return Ok(ZipArchive { bytes, entries: Vec::new() });
        }
        if end.central_size > end.position {
            return Err(zip_error("invalid END header (bad central directory size)"));
        }
        let central = end.position - end.central_size;
        let base = central - end.central_offset;
        if base < 0 {
            return Err(zip_error("invalid END header (bad central directory offset)"));
        }
        if end.central_size > MAX_CENTRAL_SIZE {
            return Err(zip_error("invalid END header (central directory size too large)"));
        }
        if end.total < 0 || end.total > end.central_size / CENTRAL_HEADER as i64 {
            return Err(zip_error("invalid END header (total entries count too large)"));
        }
        let table = bytes
            .get(central as usize..(central + end.central_size) as usize)
            .ok_or_else(|| zip_error("read CEN tables failed"))?;
        let entries = central_entries(table, base as usize)?;
        Ok(ZipArchive { bytes, entries })
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    pub fn entry(&self, name: &str) -> Option<&ZipEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    pub fn read(&self, entry: &ZipEntry) -> Result<Vec<u8>, String> {
        let stored = self.stored(entry)?;
        let start = stored.offset as usize;
        let data = &self.bytes[start..start + stored.length as usize];
        if stored.deflated { inflate(data).map_err(|error| zip_error(&error.to_string())) } else { Ok(data.to_vec()) }
    }

    pub fn stored(&self, entry: &ZipEntry) -> Result<Stored, String> {
        let header = self.bytes.get(entry.local_header..).unwrap_or_default();
        if header.len() < LOCAL_HEADER {
            return Err(zip_error("ZipFile error reading zip file"));
        }
        if int(header, 0) != LOCAL_SIGNATURE {
            return Err(zip_error("ZipFile invalid LOC header (bad signature)"));
        }
        let start = (entry.local_header + LOCAL_HEADER + usize::from(short(header, 26)) + usize::from(short(header, 28))).min(self.bytes.len());
        let length = entry.compressed.min(self.bytes.len() - start);
        let length = u32::try_from(length).map_err(|_| zip_error("ZipFile entry too large"))?;
        Ok(Stored { offset: start as u64, length, deflated: entry.method == DEFLATED })
    }
}

pub fn inflate(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    DeflateDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

fn zip_error(message: &str) -> String {
    format!("{ZIP_EXCEPTION}: {message}")
}

fn short(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn int(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn long(bytes: &[u8], at: usize) -> i64 {
    let mut value = [0; LONG_BYTES];
    value.copy_from_slice(&bytes[at..at + LONG_BYTES]);
    i64::from_le_bytes(value)
}

fn find_end(bytes: &[u8]) -> Option<End> {
    if bytes.len() < END_HEADER {
        return None;
    }
    let lowest = bytes.len().saturating_sub(END_HEADER + MAX_COMMENT);
    for position in (lowest..=bytes.len() - END_HEADER).rev() {
        if int(bytes, position) != END_SIGNATURE {
            continue;
        }
        let end = End {
            position: position as i64,
            central_size: i64::from(int(bytes, position + 12)),
            central_offset: i64::from(int(bytes, position + 16)),
            total: i64::from(short(bytes, position + 10)),
        };
        let comment = usize::from(short(bytes, position + 20));
        if position + END_HEADER + comment != bytes.len() && !plausible(bytes, &end) {
            continue;
        }
        return Some(zip64_end(bytes, end));
    }
    None
}

fn plausible(bytes: &[u8], end: &End) -> bool {
    let central = end.position - end.central_size;
    let local = central - end.central_offset;
    if central < 0 || local < 0 {
        return false;
    }
    let signature = |at: i64| bytes.get(at as usize..at as usize + INT_BYTES).map(|_| int(bytes, at as usize));
    signature(central) == Some(CENTRAL_SIGNATURE) && signature(local) == Some(LOCAL_SIGNATURE)
}

fn zip64_end(bytes: &[u8], end: End) -> End {
    let Some(locator) = (end.position as usize).checked_sub(ZIP64_LOCATOR_HEADER) else {
        return end;
    };
    if int(bytes, locator) != ZIP64_LOCATOR_SIGNATURE {
        return end;
    }
    let position = long(bytes, locator + 8);
    let record = usize::try_from(position)
        .ok()
        .and_then(|at| bytes.get(at..at.checked_add(ZIP64_END_HEADER)?));
    let Some(record) = record.filter(|record| int(record, 0) == ZIP64_END_SIGNATURE) else {
        return end;
    };
    let (central_size, central_offset, total) = (long(record, 40), long(record, 48), long(record, 32));
    if central_size != end.central_size && end.central_size != ZIP64_MAGIC
        || central_offset != end.central_offset && end.central_offset != ZIP64_MAGIC
        || total != end.total && end.total != ZIP64_MAGIC_COUNT
    {
        return end;
    }
    End {
        position,
        central_size,
        central_offset,
        total,
    }
}

fn central_entries(central: &[u8], base: usize) -> Result<Vec<ZipEntry>, String> {
    let mut entries = Vec::new();
    let mut position = 0;
    while position + CENTRAL_HEADER <= central.len() {
        let entry = Central { table: central, at: position };
        if int(central, position) != CENTRAL_SIGNATURE {
            return Err(zip_error("invalid CEN header (bad signature)"));
        }
        let method = short(central, position + 10);
        if short(central, position + 8) & ENCRYPTED != 0 {
            return Err(zip_error("invalid CEN header (encrypted entry)"));
        }
        if method != STORED && method != DEFLATED {
            return Err(zip_error(&format!("invalid CEN header (bad compression method: {method})")));
        }
        let name_length = usize::from(short(central, position + 28));
        let extra_length = usize::from(short(central, position + 30));
        let header = CENTRAL_HEADER + name_length + extra_length + usize::from(short(central, position + 32));
        if header > MAX_HEADER || position + header > central.len() {
            return Err(zip_error("invalid CEN header (bad header size)"));
        }
        let name_start = position + CENTRAL_HEADER;
        let extra_start = name_start + name_length;
        if extra_length > 0 {
            entry.check_extra(extra_start, extra_length)?;
        } else if entry.any_magic() {
            return Err(zip_error("Invalid CEN header (invalid zip64 extra len size)"));
        }
        let name = String::from_utf8(central[name_start..extra_start].to_vec())
            .map_err(|_| zip_error("invalid CEN header (bad entry name or comment)"))?;
        let (compressed, local) = entry.zip64_values(extra_start, extra_length);
        entries.push(ZipEntry {
            name,
            method,
            compressed: compressed as usize,
            local_header: base + local as usize,
        });
        position += header;
    }
    Ok(entries)
}

struct Central<'a> {
    table: &'a [u8],
    at: usize,
}

impl Central<'_> {
    fn compressed(&self) -> i64 {
        i64::from(int(self.table, self.at + 20))
    }

    fn size(&self) -> i64 {
        i64::from(int(self.table, self.at + 24))
    }

    fn local(&self) -> i64 {
        i64::from(int(self.table, self.at + 42))
    }

    fn disk(&self) -> i64 {
        i64::from(short(self.table, self.at + 34))
    }

    fn any_magic(&self) -> bool {
        self.compressed() == ZIP64_MAGIC || self.size() == ZIP64_MAGIC || self.local() == ZIP64_MAGIC || self.disk() == ZIP64_MAGIC_COUNT
    }

    fn check_extra(&self, start: usize, length: usize) -> Result<(), String> {
        let end = start + length;
        let mut offset = start;
        while offset + INT_BYTES <= end {
            let tag = short(self.table, offset);
            let size = usize::from(short(self.table, offset + 2));
            offset += INT_BYTES;
            if offset + size > end {
                return Err(zip_error(&format!(
                    "Invalid CEN header (invalid extra data field size for tag: 0x{tag:04x} at {})",
                    self.at
                )));
            }
            if tag == ZIP64_EXTRA {
                self.check_zip64(offset, size)?;
            }
            offset += size;
        }
        Ok(())
    }

    fn check_zip64(&self, mut offset: usize, mut size: usize) -> Result<(), String> {
        if size == 0 {
            if self.any_magic() {
                return Err(zip_error("Invalid CEN header (invalid zip64 extra data field size)"));
            }
            return Ok(());
        }
        let magic = |value: i64| if value == ZIP64_MAGIC { LONG_BYTES } else { 0 };
        let disk = if self.disk() == ZIP64_MAGIC_COUNT { INT_BYTES } else { 0 };
        if magic(self.compressed()) + magic(self.size()) + magic(self.local()) + disk != size {
            return Err(zip_error("Invalid CEN header (invalid zip64 extra data field size)"));
        }
        let fields = [
            (self.size(), "Invalid zip64 extra block size value", "Invalid Zip64 extra block, missing size"),
            (self.compressed(), "Invalid zip64 extra block compressed size value", "Invalid Zip64 extra block, missing compressed size"),
            (self.local(), "Invalid zip64 extra block LOC OFFSET value", "Invalid Zip64 extra block, missing LOC offset value"),
        ];
        for (value, negative, missing) in fields {
            if value != ZIP64_MAGIC {
                continue;
            }
            if size < LONG_BYTES {
                return Err(zip_error(missing));
            }
            if long(self.table, offset) < 0 {
                return Err(zip_error(negative));
            }
            offset += LONG_BYTES;
            size -= LONG_BYTES;
        }
        Ok(())
    }

    fn zip64_values(&self, start: usize, length: usize) -> (i64, i64) {
        let mut values = [self.size(), self.compressed(), self.local()];
        let end = start + length;
        let mut offset = start;
        while offset + INT_BYTES < end {
            let tag = short(self.table, offset);
            let mut remaining = usize::from(short(self.table, offset + 2));
            offset += INT_BYTES;
            if offset + remaining > end {
                break;
            }
            if tag != ZIP64_EXTRA {
                offset += remaining;
                continue;
            }
            for value in &mut values {
                if *value != ZIP64_MAGIC {
                    continue;
                }
                if remaining < LONG_BYTES {
                    break;
                }
                *value = long(self.table, offset);
                remaining -= LONG_BYTES;
                offset += LONG_BYTES;
            }
            break;
        }
        (values[1], values[2])
    }
}
