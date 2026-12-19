use std::sync::{Arc, LazyLock};

use calcite_nbt::{Compound, Tag};

static EMPTY_DATA: LazyLock<Arc<Vec<u64>>> = LazyLock::new(|| Arc::new(Vec::new()));

#[derive(Clone, Copy)]
pub enum Kind {
    Blocks,
    Biomes,
    NoiseBiomes,
}

impl Kind {
    pub fn entry_count(self) -> usize {
        match self {
            Kind::Blocks | Kind::Biomes => 4096,
            Kind::NoiseBiomes => 64,
        }
    }

    fn memory_bits(self, palette_size: usize, global_bits: u8) -> (u8, bool) {
        match ceil_log2(palette_size) {
            0 => (0, false),
            bits => self.resized_bits(bits, global_bits),
        }
    }

    fn resized_bits(self, bits: u8, global_bits: u8) -> (u8, bool) {
        match (self, bits) {
            (Kind::Blocks, 1..=4) => (4, false),
            (Kind::Blocks | Kind::Biomes, 1..=8) | (Kind::NoiseBiomes, 1..=3) => (bits, false),
            _ => (global_bits, true),
        }
    }

    fn disk_bits(self, palette_size: usize) -> u8 {
        let bits = ceil_log2(palette_size);
        match (self, bits) {
            (Kind::Blocks, 1..=4) => 4,
            _ => bits,
        }
    }
}

pub fn ceil_log2(value: usize) -> u8 {
    if value <= 1 {
        0
    } else {
        (usize::BITS - (value - 1).leading_zeros()) as u8
    }
}

pub fn long_count(bits: u8, entries: usize) -> usize {
    if bits == 0 {
        return 0;
    }
    let per_long = 64 / usize::from(bits);
    entries.div_ceil(per_long)
}

#[derive(Clone)]
pub enum Palette {
    Single(u32),
    Indirect(Vec<u32>),
    Global,
}

#[derive(Clone)]
pub struct Container {
    pub palette: Palette,
    pub bits: u8,
    pub data: Arc<Vec<u64>>,
}

impl Container {
    pub fn single(value: u32) -> Container {
        Container {
            palette: Palette::Single(value),
            bits: 0,
            data: Arc::clone(&EMPTY_DATA),
        }
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> u32 {
        match &self.palette {
            Palette::Single(value) => *value,
            Palette::Indirect(entries) => {
                let id = read(&self.data, self.bits, index) as usize;
                entries.get(id).copied().unwrap_or(0)
            }
            Palette::Global => read(&self.data, self.bits, index),
        }
    }

    pub fn maybe_has(&self, test: impl Fn(u32) -> bool) -> bool {
        match &self.palette {
            Palette::Single(value) => test(*value),
            Palette::Indirect(entries) => entries.iter().any(|&entry| test(entry)),
            Palette::Global => true,
        }
    }

    pub fn unpack_into(&self, out: &mut [u32]) {
        let entries = match &self.palette {
            Palette::Single(value) => return out.fill(*value),
            Palette::Indirect(entries) => Some(entries.as_slice()),
            Palette::Global => None,
        };
        let bits = usize::from(self.bits);
        let mask = (1u64 << bits) - 1;
        let per_long = 64 / bits;
        match entries {
            Some(entries) if bits == 4 && entries.len() >= 16 => {
                for (values, &long) in out.chunks_mut(16).zip(self.data.iter()) {
                    let mut word = long;
                    for value in values {
                        *value = entries[(word & 0xF) as usize];
                        word >>= 4;
                    }
                }
            }
            Some(entries) => {
                for (values, &long) in out.chunks_mut(per_long).zip(self.data.iter()) {
                    let mut word = long;
                    for value in values {
                        let id = (word & mask) as usize;
                        *value = entries.get(id).copied().unwrap_or(0);
                        word >>= bits;
                    }
                }
            }
            None => {
                for (values, &long) in out.chunks_mut(per_long).zip(self.data.iter()) {
                    let mut word = long;
                    for value in values {
                        *value = (word & mask) as u32;
                        word >>= bits;
                    }
                }
            }
        }
    }

    pub fn unpack(
        kind: Kind,
        global_bits: u8,
        palette: Vec<u32>,
        data: Option<&[i64]>,
    ) -> Result<Container, String> {
        let entries = kind.entry_count();
        let (bits, global) = kind.memory_bits(palette.len(), global_bits);
        if bits == 0 {
            let value = palette.first().copied().unwrap_or(0);
            return Ok(Container::single(value));
        }
        let data = data.ok_or("Missing values for non-zero storage")?;
        let disk_bits = kind.disk_bits(palette.len());
        let expected = long_count(disk_bits, entries);
        if data.len() != expected {
            return Err(format!(
                "Failed to read PalettedContainer: Invalid length given for storage, got: {} but expected: {expected}",
                data.len()
            ));
        }
        let longs: Vec<u64> = data.iter().map(|&value| value as u64).collect();
        if !global {
            return Ok(Container {
                palette: Palette::Indirect(palette),
                bits,
                data: Arc::new(longs),
            });
        }
        let mut repacked = vec![0u64; long_count(bits, entries)];
        for index in 0..entries {
            let slot = read(&longs, disk_bits, index) as usize;
            let value = palette.get(slot).copied().unwrap_or(0);
            write(&mut repacked, bits, index, value);
        }
        Ok(Container {
            palette: Palette::Global,
            bits,
            data: Arc::new(repacked),
        })
    }

    pub fn from_ids(kind: Kind, palette: Palette, bits: u8, id: impl Fn(usize) -> u32) -> Container {
        if bits == 0 {
            return Container { palette, bits, data: Arc::clone(&EMPTY_DATA) };
        }
        let entries = kind.entry_count();
        let width = usize::from(bits);
        let per_long = 64 / width;
        let longs = entries.div_ceil(per_long);
        let mut data = Vec::with_capacity(longs);
        let mut index = 0;
        for _ in 0..longs {
            let count = per_long.min(entries - index);
            let mut word = 0u64;
            let mut shift = 0;
            for _ in 0..count {
                word |= u64::from(id(index)) << shift;
                shift += width;
                index += 1;
            }
            data.push(word);
        }
        Container { palette, bits, data: Arc::new(data) }
    }

    pub fn unpack_ids_into(&self, out: &mut [u8]) {
        assert!(self.bits <= 8, "palette indices of {} bits don't fit a byte", self.bits);
        if self.bits == 0 {
            return out.fill(0);
        }
        let bits = usize::from(self.bits);
        let mask = (1u64 << bits) - 1;
        for (values, &long) in out.chunks_mut(64 / bits).zip(self.data.iter()) {
            for (slot, value) in values.iter_mut().enumerate() {
                *value = ((long >> (slot * bits)) & mask) as u8;
            }
        }
    }

    pub fn id_at(&self, index: usize) -> u32 {
        if self.bits == 0 { 0 } else { read(&self.data, self.bits, index) }
    }

    pub fn get_and_set(&mut self, kind: Kind, global_bits: u8, index: usize, value: u32) -> u32 {
        let id = self.id_for(kind, global_bits, value);
        let old = if self.bits == 0 {
            0
        } else {
            let old = read(&self.data, self.bits, index);
            write(Arc::make_mut(&mut self.data).as_mut_slice(), self.bits, index, id);
            old
        };
        self.value_for(old)
    }

    pub fn fill(&mut self, kind: Kind, global_bits: u8, indices: std::ops::Range<usize>, value: u32) {
        let id = self.id_for(kind, global_bits, value);
        if self.bits == 0 {
            return;
        }
        let data = Arc::make_mut(&mut self.data);
        for index in indices {
            write(data, self.bits, index, id);
        }
    }

    fn value_for(&self, id: u32) -> u32 {
        match &self.palette {
            Palette::Single(value) => *value,
            Palette::Indirect(entries) => entries.get(id as usize).copied().unwrap_or(0),
            Palette::Global => id,
        }
    }

    fn id_for(&mut self, kind: Kind, global_bits: u8, value: u32) -> u32 {
        match &mut self.palette {
            Palette::Single(single) if *single == value => 0,
            Palette::Single(_) => self.resize(kind, global_bits, 1, value),
            Palette::Indirect(entries) => match entries.iter().position(|&entry| entry == value) {
                Some(id) => id as u32,
                None if entries.len() < 1 << self.bits => {
                    entries.push(value);
                    (entries.len() - 1) as u32
                }
                None => {
                    let bits = self.bits + 1;
                    self.resize(kind, global_bits, bits, value)
                }
            },
            Palette::Global => value,
        }
    }

    fn resize(&mut self, kind: Kind, global_bits: u8, bits: u8, added: u32) -> u32 {
        let (memory_bits, global) = kind.resized_bits(bits, global_bits);
        let mut resized = Container {
            palette: if global { Palette::Global } else { Palette::Indirect(Vec::new()) },
            bits: memory_bits,
            data: Arc::new(vec![0; long_count(memory_bits, kind.entry_count())]),
        };
        match &self.palette {
            Palette::Single(value) => {
                let id = resized.id_for(kind, global_bits, *value);
                let data = Arc::make_mut(&mut resized.data);
                for index in 0..kind.entry_count() {
                    write(data, memory_bits, index, id);
                }
            }
            _ => {
                let mut last_old = None;
                let mut new_id = 0;
                for index in 0..kind.entry_count() {
                    let old = read(&self.data, self.bits, index);
                    if last_old != Some(old) {
                        new_id = resized.id_for(kind, global_bits, self.value_for(old));
                        last_old = Some(old);
                    }
                    write(Arc::make_mut(&mut resized.data).as_mut_slice(), memory_bits, index, new_id);
                }
            }
        }
        let id = resized.id_for(kind, global_bits, added);
        *self = resized;
        id
    }

    pub fn pack(&self, kind: Kind) -> (Vec<u32>, Option<Vec<i64>>) {
        let entries = kind.entry_count();
        match &self.palette {
            Palette::Single(value) => (vec![*value], None),
            Palette::Indirect(known) => {
                let src_bits = usize::from(self.bits);
                let src_mask = (1u64 << src_bits) - 1;
                let src_per_long = 64 / src_bits;
                let mut palette: Vec<u32> = Vec::with_capacity(known.len());
                let mut remap = [u32::MAX; 256];
                let mut contents = [0u16; 4096];
                let mut out_index = 0;
                for &long in self.data.iter() {
                    let count = src_per_long.min(entries - out_index);
                    let mut word = long;
                    for _ in 0..count {
                        let id = (word & src_mask) as usize;
                        word >>= src_bits;
                        let mapped = if remap[id] != u32::MAX {
                            remap[id]
                        } else {
                            let value = known.get(id).copied().unwrap_or(0);
                            let slot = match palette.iter().position(|&p| p == value) {
                                Some(slot) => slot as u32,
                                None => {
                                    palette.push(value);
                                    (palette.len() - 1) as u32
                                }
                            };
                            remap[id] = slot;
                            slot
                        };
                        contents[out_index] = mapped as u16;
                        out_index += 1;
                    }
                }
                let bits = kind.disk_bits(palette.len());
                if bits == 0 {
                    return (palette, None);
                }
                (palette, Some(pack_u16_to_i64(&contents[..entries], bits)))
            }
            Palette::Global => {
                let src_bits = usize::from(self.bits);
                let src_mask = (1u64 << src_bits) - 1;
                let src_per_long = 64 / src_bits;
                let mut palette: Vec<u32> = Vec::new();
                let mut contents = [0u16; 4096];
                let mut last = u32::MAX;
                let mut written = 0u16;
                let mut out_index = 0;
                for &long in self.data.iter() {
                    let count = src_per_long.min(entries - out_index);
                    let mut word = long;
                    for _ in 0..count {
                        let value = (word & src_mask) as u32;
                        word >>= src_bits;
                        if value != last {
                            last = value;
                            written = match palette.iter().position(|&p| p == value) {
                                Some(slot) => slot as u16,
                                None => {
                                    palette.push(value);
                                    (palette.len() - 1) as u16
                                }
                            };
                        }
                        contents[out_index] = written;
                        out_index += 1;
                    }
                }
                let bits = kind.disk_bits(palette.len());
                if bits == 0 {
                    return (palette, None);
                }
                (palette, Some(pack_u16_to_i64(&contents[..entries], bits)))
            }
        }
    }

    pub fn counts<const N: usize>(&self, mut weigh: impl FnMut(u32) -> [u16; N]) -> [u16; N] {
        let mut totals = [0u16; N];
        let mut add = |weights: [u16; N], count: u16| {
            for (total, weight) in totals.iter_mut().zip(weights) {
                *total += weight * count;
            }
        };
        match &self.palette {
            Palette::Single(value) => add(weigh(*value), 4096),
            Palette::Indirect(entries) => {
                let bits = usize::from(self.bits);
                let mask = (1u64 << bits) - 1;
                let per_long = 64 / bits;
                let mut occurrences = [0u16; 256];
                let mut remaining = 4096usize;
                for &long in self.data.iter() {
                    let count = per_long.min(remaining);
                    remaining -= count;
                    let mut word = long;
                    for _ in 0..count {
                        occurrences[(word & mask) as usize] += 1;
                        word >>= bits;
                    }
                }
                let limit = entries.len().max(1 << bits).min(256);
                for (slot, &count) in occurrences[..limit].iter().enumerate() {
                    if count > 0 {
                        add(weigh(entries.get(slot).copied().unwrap_or(0)), count);
                    }
                }
            }
            Palette::Global => {
                let bits = usize::from(self.bits);
                let mask = (1u64 << bits) - 1;
                let per_long = 64 / bits;
                let mut remaining = 4096usize;
                for &long in self.data.iter() {
                    let count = per_long.min(remaining);
                    remaining -= count;
                    let mut word = long;
                    for _ in 0..count {
                        add(weigh((word & mask) as u32), 1);
                        word >>= bits;
                    }
                }
            }
        }
        totals
    }
}

const RECIPROCAL_SHIFT: u32 = 32;
static RECIPROCALS: [u64; 65] = reciprocals();
static PER_LONG: [usize; 65] = per_long();

const fn per_long() -> [usize; 65] {
    let mut table = [0; 65];
    let mut bits = 1;
    while bits <= 64 {
        table[bits] = 64 / bits;
        bits += 1;
    }
    table
}

const fn reciprocals() -> [u64; 65] {
    let mut table = [0; 65];
    let mut bits = 1;
    while bits <= 64 {
        table[bits] = (1u64 << RECIPROCAL_SHIFT).div_ceil(64 / bits as u64);
        bits += 1;
    }
    table
}

#[inline(always)]
fn locate(bits: u8, index: usize) -> (usize, usize) {
    let width = usize::from(bits);
    let long = ((index as u64 * RECIPROCALS[width]) >> RECIPROCAL_SHIFT) as usize;
    (long, (index - long * PER_LONG[width]) * width)
}

fn pack_u16_to_i64(contents: &[u16], bits: u8) -> Vec<i64> {
    let width = usize::from(bits);
    let per_long = 64 / width;
    let mut data = Vec::with_capacity(contents.len().div_ceil(per_long));
    for chunk in contents.chunks(per_long) {
        let mut word = 0u64;
        let mut shift = 0;
        for &id in chunk {
            word |= u64::from(id) << shift;
            shift += width;
        }
        data.push(word as i64);
    }
    data
}

#[inline(always)]
fn read(data: &[u64], bits: u8, index: usize) -> u32 {
    if bits == 4 {
        return ((data[index >> 4] >> ((index & 15) << 2)) & 0xF) as u32;
    }
    if bits == 8 {
        return ((data[index >> 3] >> ((index & 7) << 3)) & 0xFF) as u32;
    }
    let (long, shift) = locate(bits, index);
    ((data[long] >> shift) & ((1u64 << bits) - 1)) as u32
}

fn write(data: &mut [u64], bits: u8, index: usize, value: u32) {
    let (long, shift) = locate(bits, index);
    let mask = ((1u64 << bits) - 1) << shift;
    let slot = &mut data[long];
    *slot = (*slot & !mask) | ((u64::from(value) << shift) & mask);
}

pub fn palette_entries(container: &Compound) -> Option<(&[Tag], Option<&[i64]>)> {
    Some((container.list("palette")?, container.long_array("data")))
}
