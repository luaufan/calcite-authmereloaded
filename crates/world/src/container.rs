use calcite_nbt::{Compound, Tag};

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
    pub data: Vec<u64>,
}

impl Container {
    pub fn single(value: u32) -> Container {
        Container {
            palette: Palette::Single(value),
            bits: 0,
            data: Vec::new(),
        }
    }

    #[inline]
    pub fn get(&self, index: usize) -> u32 {
        match &self.palette {
            Palette::Single(value) => *value,
            Palette::Indirect(entries) => entries
                .get(read(&self.data, self.bits, index) as usize)
                .copied()
                .unwrap_or(0),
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
            Palette::Indirect(entries) => Some(entries),
            Palette::Global => None,
        };
        let bits = usize::from(self.bits);
        let mask = (1u64 << bits) - 1;
        for (values, &long) in out.chunks_mut(64 / bits).zip(&self.data) {
            for (slot, value) in values.iter_mut().enumerate() {
                let id = ((long >> (slot * bits)) & mask) as u32;
                *value = entries.map_or(id, |entries| entries.get(id as usize).copied().unwrap_or(0));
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
                data: longs,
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
            data: repacked,
        })
    }

    pub fn from_ids(kind: Kind, palette: Palette, bits: u8, id: impl Fn(usize) -> u32) -> Container {
        if bits == 0 {
            return Container { palette, bits, data: Vec::new() };
        }
        let mut data = vec![0; long_count(bits, kind.entry_count())];
        for index in 0..kind.entry_count() {
            write(&mut data, bits, index, id(index));
        }
        Container { palette, bits, data }
    }

    pub fn unpack_ids_into(&self, out: &mut [u8]) {
        assert!(self.bits <= 8, "palette indices of {} bits don't fit a byte", self.bits);
        if self.bits == 0 {
            return out.fill(0);
        }
        let bits = usize::from(self.bits);
        let mask = (1u64 << bits) - 1;
        for (values, &long) in out.chunks_mut(64 / bits).zip(&self.data) {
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
            write(&mut self.data, self.bits, index, id);
            old
        };
        self.value_for(old)
    }

    pub fn fill(&mut self, kind: Kind, global_bits: u8, indices: std::ops::Range<usize>, value: u32) {
        let id = self.id_for(kind, global_bits, value);
        if self.bits == 0 {
            return;
        }
        for index in indices {
            write(&mut self.data, self.bits, index, id);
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
            data: vec![0; long_count(memory_bits, kind.entry_count())],
        };
        match &self.palette {
            Palette::Single(value) => {
                let id = resized.id_for(kind, global_bits, *value);
                for index in 0..kind.entry_count() {
                    write(&mut resized.data, memory_bits, index, id);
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
                    write(&mut resized.data, memory_bits, index, new_id);
                }
            }
        }
        let id = resized.id_for(kind, global_bits, added);
        *self = resized;
        id
    }

    pub fn pack(&self, kind: Kind) -> (Vec<u32>, Option<Vec<i64>>) {
        let entries = kind.entry_count();
        let mut palette: Vec<u32> = Vec::new();
        let mut written_for = |value: u32| match palette.iter().position(|&known| known == value) {
            Some(id) => id as u32,
            None => {
                palette.push(value);
                (palette.len() - 1) as u32
            }
        };
        let contents: Vec<u32> = match &self.palette {
            Palette::Single(value) => vec![written_for(*value); entries],
            Palette::Indirect(known) => {
                let mut remap = vec![u32::MAX; 1 << self.bits];
                (0..entries)
                    .map(|index| {
                        let id = read(&self.data, self.bits, index) as usize;
                        if remap[id] == u32::MAX {
                            remap[id] = written_for(known.get(id).copied().unwrap_or(0));
                        }
                        remap[id]
                    })
                    .collect()
            }
            Palette::Global => {
                let mut last = None;
                let mut written = 0;
                (0..entries)
                    .map(|index| {
                        let value = read(&self.data, self.bits, index);
                        if last != Some(value) {
                            last = Some(value);
                            written = written_for(value);
                        }
                        written
                    })
                    .collect()
            }
        };
        let bits = kind.disk_bits(palette.len());
        if bits == 0 {
            return (palette, None);
        }
        let mut data = vec![0u64; long_count(bits, entries)];
        for (index, &id) in contents.iter().enumerate() {
            write(&mut data, bits, index, id);
        }
        (palette, Some(data.into_iter().map(|long| long as i64).collect()))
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
                let mut occurrences = vec![0u16; entries.len().max(1 << self.bits)];
                for index in 0..4096 {
                    occurrences[read(&self.data, self.bits, index) as usize] += 1;
                }
                for (slot, &count) in occurrences.iter().enumerate() {
                    if count > 0 {
                        add(weigh(entries.get(slot).copied().unwrap_or(0)), count);
                    }
                }
            }
            Palette::Global => {
                for index in 0..4096 {
                    add(weigh(read(&self.data, self.bits, index)), 1);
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

#[inline]
fn locate(bits: u8, index: usize) -> (usize, usize) {
    let width = usize::from(bits);
    let long = ((index as u64 * RECIPROCALS[width]) >> RECIPROCAL_SHIFT) as usize;
    (long, (index - long * PER_LONG[width]) * width)
}

#[inline]
fn read(data: &[u64], bits: u8, index: usize) -> u32 {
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
