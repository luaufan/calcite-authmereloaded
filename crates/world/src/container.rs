use calcite_nbt::{Compound, Tag};
use calcite_rows::{Folding, MAX_WORDS, SoleArc, ThinArc, folded_word, index_words};

const IDS_PER_WORD: usize = 4;
const ID_BITS: usize = 16;
const MOST_WORDS: usize = 1024;
const MOST_PALETTE_WORDS: usize = 256 / IDS_PER_WORD;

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

#[derive(Clone, Copy)]
pub enum Palette<'a> {
    Single(u32),
    Indirect(Entries<'a>),
    Global,
}

#[derive(Clone, Copy)]
pub struct Entries<'a> {
    words: &'a [u64],
    len: usize,
}

impl<'a> Entries<'a> {
    pub fn len(self) -> usize {
        self.len
    }

    pub fn is_empty(self) -> bool {
        self.len == 0
    }

    #[inline(always)]
    pub fn get(self, id: usize) -> Option<u32> {
        (id < self.len).then(|| entry(self.words, id))
    }

    pub fn iter(self) -> impl Iterator<Item = u32> + 'a {
        (0..self.len).map(move |id| entry(self.words, id))
    }
}

#[inline(always)]
fn entry(words: &[u64], id: usize) -> u32 {
    (words[id / IDS_PER_WORD] >> (id % IDS_PER_WORD * ID_BITS) & 0xFFFF) as u32
}

fn set_entry(words: &mut [u64], id: usize, value: u16) {
    let shift = id % IDS_PER_WORD * ID_BITS;
    let word = &mut words[id / IDS_PER_WORD];
    *word = *word & !(0xFFFF << shift) | u64::from(value) << shift;
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Head {
    bits: u8,
    global: bool,
    palette_len: u16,
    palette_words: u16,
    folded_words: u16,
}

#[derive(Clone)]
struct Stored {
    head: Head,
    slice: ThinArc<(), u64>,
}

impl Stored {
    #[inline(always)]
    fn slice(&self) -> &[u64] {
        &self.slice.slice
    }
}

#[derive(Clone)]
enum Content {
    Single(u32),
    Stored(Stored),
}

#[derive(Clone)]
pub struct Container(Content);

#[inline(always)]
fn word(stored: &Stored, at: usize) -> u64 {
    let head = &stored.head;
    let start = usize::from(head.palette_words);
    match usize::from(head.folded_words) {
        0 => stored.slice()[start + at],
        words => folded_word(&stored.slice()[start..], index_words(words), at),
    }
}

#[inline(always)]
fn read(stored: &Stored, index: usize) -> u32 {
    let bits = stored.head.bits;
    if bits == 4 {
        return (word(stored, index >> 4) >> ((index & 15) << 2) & 0xF) as u32;
    }
    let (long, shift) = locate(bits, index);
    (word(stored, long) >> shift & ((1u64 << bits) - 1)) as u32
}

#[inline(always)]
fn value_of(stored: &Stored, id: u32) -> u32 {
    let head = &stored.head;
    if head.global {
        return id;
    }
    if id < u32::from(head.palette_len) { entry(stored.slice(), id as usize) } else { 0 }
}

fn joined_nibbles(bytes: [u8; 8]) -> u64 {
    let spread = u64::from_le_bytes(bytes);
    let pairs = (spread | spread >> 4) & 0x00FF_00FF_00FF_00FF;
    let quads = (pairs | pairs >> 8) & 0x0000_FFFF_0000_FFFF;
    (quads | quads >> 16) & 0xFFFF_FFFF
}

fn assemble(bits: u8, palette: Option<&[u16]>, words: &[u64], fold: bool) -> Stored {
    let mut buffer = [0u64; MOST_PALETTE_WORDS + MOST_WORDS];
    let mut folding = Folding::new();
    let folded = if fold { folding.fold(words) } else { None };
    let palette_words = match (palette, folded) {
        (None, _) => 0,
        (Some(palette), Some(_)) => palette.len().div_ceil(IDS_PER_WORD),
        (Some(_), None) => (1usize << bits).div_ceil(IDS_PER_WORD),
    };
    let palette = palette.unwrap_or_default();
    for (id, &value) in palette.iter().enumerate() {
        set_entry(&mut buffer, id, value);
    }
    let kept = folded.unwrap_or(words);
    let len = palette_words + kept.len();
    buffer[palette_words..len].copy_from_slice(kept);
    let head = Head {
        bits,
        global: palette.is_empty(),
        palette_len: palette.len() as u16,
        palette_words: palette_words as u16,
        folded_words: if folded.is_some() { words.len() as u16 } else { 0 },
    };
    Stored { head, slice: ThinArc::from_header_and_slice((), &buffer[..len]) }
}

fn palette_values(stored: &Stored) -> Vec<u16> {
    (0..usize::from(stored.head.palette_len)).map(|id| entry(stored.slice(), id) as u16).collect()
}

fn kept_palette<'a>(stored: &Stored, values: &'a [u16]) -> Option<&'a [u16]> {
    (!stored.head.global).then_some(values)
}

fn with_words<R>(stored: &Stored, look: impl FnOnce(&[u64]) -> R) -> R {
    let head = &stored.head;
    let start = usize::from(head.palette_words);
    let words = usize::from(head.folded_words);
    if words == 0 {
        return look(&stored.slice()[start..]);
    }
    let mut unfolded = [0; MAX_WORDS];
    let folded = &stored.slice()[start..];
    for (at, word) in unfolded[..words].iter_mut().enumerate() {
        *word = folded_word(folded, index_words(words), at);
    }
    look(&unfolded[..words])
}

fn write_through(stored: &mut Stored, change: impl FnOnce(&mut u16, usize, &mut [u64])) {
    if stored.head.folded_words != 0 || ThinArc::strong_count(&stored.slice) != 1 {
        let palette = palette_values(stored);
        *stored = with_words(stored, |words| assemble(stored.head.bits, kept_palette(stored, &palette), words, false));
    }
    let Stored { head, slice } = stored;
    slice.with_arc_mut(|slice| {
        let slice = SoleArc::get_mut(slice).expect("a container being written has one owner").slice_mut();
        change(&mut head.palette_len, usize::from(head.palette_words), slice);
    });
}

fn position(stored: &Stored, value: u32) -> Option<usize> {
    (0..usize::from(stored.head.palette_len)).find(|&id| entry(stored.slice(), id) == value)
}

fn placed(palette: &mut Vec<u16>, value: u32) -> u16 {
    let value = narrow(value);
    let id = palette.iter().position(|&known| known == value).unwrap_or_else(|| {
        palette.push(value);
        palette.len() - 1
    });
    id as u16
}

fn narrow(value: u32) -> u16 {
    u16::try_from(value).expect("block states and biomes have ids of 16 bits")
}

impl Container {
    pub fn single(value: u32) -> Container {
        Container(Content::Single(value))
    }

    pub fn indirect(kind: Kind, palette: &[u16], bits: u8, id: impl Fn(usize) -> u32) -> Container {
        Container::from_ids(kind, Some(palette), bits, id)
    }

    pub(crate) fn blocks_from_bytes(palette: &[u16], bits: u8, ids: &[u8; 4096]) -> Container {
        if bits != 4 {
            return Container::indirect(Kind::Blocks, palette, bits, |slot| u32::from(ids[slot]));
        }
        let mut words = [0u64; 4096 / 16];
        for (word, ids) in words.iter_mut().zip(ids.as_chunks::<16>().0) {
            let (halves, _) = ids.as_chunks::<8>();
            *word = joined_nibbles(halves[0]) | joined_nibbles(halves[1]) << 32;
        }
        Container(Content::Stored(assemble(bits, Some(palette), &words, true)))
    }

    pub fn global(kind: Kind, bits: u8, value: impl Fn(usize) -> u32) -> Container {
        Container::from_ids(kind, None, bits, value)
    }

    fn from_ids(kind: Kind, palette: Option<&[u16]>, bits: u8, id: impl Fn(usize) -> u32) -> Container {
        let entries = kind.entry_count();
        let width = usize::from(bits);
        let per_long = 64 / width;
        let mut words = [0u64; MOST_WORDS];
        let longs = entries.div_ceil(per_long);
        let mut index = 0;
        for word in &mut words[..longs] {
            for slot in 0..per_long.min(entries - index) {
                *word |= u64::from(id(index)) << (slot * width);
                index += 1;
            }
        }
        Container(Content::Stored(assemble(bits, palette, &words[..longs], true)))
    }

    #[inline(always)]
    pub fn bits(&self) -> u8 {
        match &self.0 {
            Content::Single(_) => 0,
            Content::Stored(stored) => stored.head.bits,
        }
    }

    #[inline(always)]
    pub fn palette(&self) -> Palette<'_> {
        match &self.0 {
            Content::Single(value) => Palette::Single(*value),
            Content::Stored(stored) => {
                let head = &stored.head;
                if head.global {
                    return Palette::Global;
                }
                Palette::Indirect(Entries { words: stored.slice(), len: usize::from(head.palette_len) })
            }
        }
    }

    pub fn with_words<R>(&self, look: impl FnOnce(&[u64]) -> R) -> R {
        match &self.0 {
            Content::Single(_) => look(&[]),
            Content::Stored(stored) => with_words(stored, look),
        }
    }

    pub fn shared_with(self, other: &Container) -> Container {
        match (&self.0, &other.0) {
            (Content::Stored(own), Content::Stored(others)) if own.head == others.head && own.slice() == others.slice() => other.clone(),
            _ => self,
        }
    }

    pub fn compact(&mut self) {
        let Content::Stored(stored) = &mut self.0 else {
            return;
        };
        if stored.head.folded_words != 0 || ThinArc::strong_count(&stored.slice) != 1 {
            return;
        }
        let palette = palette_values(stored);
        let compacted = with_words(stored, |words| assemble(stored.head.bits, kept_palette(stored, &palette), words, true));
        if compacted.head.folded_words != 0 {
            *stored = compacted;
        }
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> u32 {
        match &self.0 {
            Content::Single(value) => *value,
            Content::Stored(stored) => value_of(stored, read(stored, index)),
        }
    }

    pub fn maybe_has(&self, test: impl Fn(u32) -> bool) -> bool {
        match self.palette() {
            Palette::Single(value) => test(value),
            Palette::Indirect(entries) => entries.iter().any(test),
            Palette::Global => true,
        }
    }

    pub fn unpack_into(&self, out: &mut [u32]) {
        let stored = match &self.0 {
            Content::Single(value) => return out.fill(*value),
            Content::Stored(stored) => stored,
        };
        let head = &stored.head;
        let bits = usize::from(head.bits);
        let mask = (1u64 << bits) - 1;
        let per_long = 64 / bits;
        let mut values = [0u32; 256];
        for (id, value) in values.iter_mut().enumerate().take(usize::from(head.palette_len)) {
            *value = entry(stored.slice(), id);
        }
        with_words(stored, |words| {
            for (out, &long) in out.chunks_mut(per_long).zip(words) {
                let mut word = long;
                for out in out {
                    let id = word & mask;
                    *out = if head.global { id as u32 } else { values[id as usize & 0xFF] };
                    word >>= bits;
                }
            }
        });
    }

    pub fn unpack(kind: Kind, global_bits: u8, palette: Vec<u32>, data: Option<&[i64]>) -> Result<Container, String> {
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
        if !global {
            let palette: Vec<u16> = palette.into_iter().map(narrow).collect();
            let longs: Vec<u64> = data.iter().map(|&value| value as u64).collect();
            return Ok(Container(Content::Stored(assemble(bits, Some(&palette), &longs, true))));
        }
        Ok(Container::global(kind, bits, |index| {
            let (long, shift) = locate(disk_bits, index);
            let slot = data[long] as u64 >> shift & ((1u64 << disk_bits) - 1);
            palette.get(slot as usize).copied().unwrap_or(0)
        }))
    }

    pub fn unpack_ids_into(&self, out: &mut [u8]) {
        let bits = usize::from(self.bits());
        assert!(bits <= 8, "palette indices of {bits} bits don't fit a byte");
        if bits == 0 {
            return out.fill(0);
        }
        let mask = (1u64 << bits) - 1;
        self.with_words(|words| {
            for (values, &long) in out.chunks_mut(64 / bits).zip(words) {
                for (slot, value) in values.iter_mut().enumerate() {
                    *value = (long >> (slot * bits) & mask) as u8;
                }
            }
        });
    }

    #[inline(always)]
    pub fn id_at(&self, index: usize) -> u32 {
        match &self.0 {
            Content::Single(_) => 0,
            Content::Stored(stored) => read(stored, index),
        }
    }

    pub fn get_and_set(&mut self, kind: Kind, global_bits: u8, index: usize, value: u32) -> u32 {
        let Some(id) = self.id_for(kind, global_bits, value) else {
            return value;
        };
        let Content::Stored(stored) = &mut self.0 else {
            return value;
        };
        let old = read(stored, index);
        if old != id {
            let (long, shift) = locate(stored.head.bits, index);
            let mask = ((1u64 << stored.head.bits) - 1) << shift;
            write_through(stored, |_, start, slice| {
                let word = &mut slice[start + long];
                *word = *word & !mask | u64::from(id) << shift;
            });
        }
        value_of(stored, old)
    }

    pub fn fill(&mut self, kind: Kind, global_bits: u8, indices: std::ops::Range<usize>, value: u32) {
        let Some(id) = self.id_for(kind, global_bits, value) else {
            return;
        };
        let Content::Stored(stored) = &mut self.0 else {
            return;
        };
        let bits = stored.head.bits;
        write_through(stored, |_, start, slice| {
            for index in indices {
                write(&mut slice[start..], bits, index, id);
            }
        });
    }

    fn id_for(&mut self, kind: Kind, global_bits: u8, value: u32) -> Option<u32> {
        let stored = match &mut self.0 {
            Content::Single(single) if *single == value => return None,
            Content::Single(_) => return Some(self.resize(kind, global_bits, 1, value)),
            Content::Stored(stored) => stored,
        };
        let Head { bits, global, palette_len, .. } = stored.head;
        if global {
            return Some(value);
        }
        if let Some(id) = position(stored, value) {
            return Some(id as u32);
        }
        if u32::from(palette_len) < 1 << bits {
            let added = narrow(value);
            write_through(stored, |len, _, slice| {
                set_entry(slice, usize::from(*len), added);
                *len += 1;
            });
            return Some(u32::from(palette_len));
        }
        Some(self.resize(kind, global_bits, bits + 1, value))
    }

    fn resize(&mut self, kind: Kind, global_bits: u8, bits: u8, added: u32) -> u32 {
        let (bits, global) = kind.resized_bits(bits, global_bits);
        let entries = kind.entry_count();
        let mut palette: Vec<u16> = Vec::new();
        let mut words = [0u64; MOST_WORDS];
        let words = &mut words[..long_count(bits, entries)];
        let mut new_id = |value: u32| if global { value } else { u32::from(placed(&mut palette, value)) };
        match &self.0 {
            Content::Single(value) => {
                let id = new_id(*value);
                (0..entries).for_each(|index| write(words, bits, index, id));
            }
            Content::Stored(stored) => {
                let mut last = None;
                for index in 0..entries {
                    let old = read(stored, index);
                    let id = match last {
                        Some((seen, id)) if seen == old => id,
                        _ => new_id(value_of(stored, old)),
                    };
                    last = Some((old, id));
                    write(words, bits, index, id);
                }
            }
        }
        let id = new_id(added);
        self.0 = Content::Stored(assemble(bits, (!global).then_some(&palette), words, false));
        id
    }

    fn pack_indirect(kind: Kind, known: Entries, width: usize, words: &[u64]) -> (Vec<u32>, Option<Vec<i64>>) {
        let entries = kind.entry_count();
        let mask = (1u64 << width) - 1;
        let per_long = 64 / width;
        let mut palette: Vec<u32> = Vec::with_capacity(known.len());
        let mut slots = [u64::MAX; 256];
        let mut packed: Vec<i64> = Vec::with_capacity(words.len());
        let mut last = None;
        for (index, &long) in words.iter().enumerate() {
            let held = per_long.min(entries - index * per_long);
            if let Some((seen, word)) = last
                && seen == long
                && held == per_long
            {
                packed.push(word);
                continue;
            }
            let mut word = 0u64;
            for entry in 0..held {
                let id = (long >> (entry * width) & mask) as usize;
                if slots[id] == u64::MAX {
                    let value = known.get(id).unwrap_or(0);
                    slots[id] = palette.iter().position(|&placed| placed == value).unwrap_or_else(|| {
                        palette.push(value);
                        palette.len() - 1
                    }) as u64;
                }
                word |= slots[id] << (entry * width);
            }
            packed.push(word as i64);
            last = Some((long, word as i64));
        }
        let bits = kind.disk_bits(palette.len());
        if bits == 0 {
            return (palette, None);
        }
        if usize::from(bits) == width {
            return (palette, Some(packed));
        }
        let ids: Vec<u16> = (0..entries).map(|index| (packed[index / per_long] as u64 >> (index % per_long * width) & mask) as u16).collect();
        (palette, Some(pack_u16_to_i64(&ids, bits)))
    }

    pub fn pack(&self, kind: Kind) -> (Vec<u32>, Option<Vec<i64>>) {
        let width = usize::from(self.bits());
        match self.palette() {
            Palette::Single(value) => (vec![value], None),
            Palette::Indirect(known) => self.with_words(|words| Container::pack_indirect(kind, known, width, words)),
            Palette::Global => self.with_words(|words| Container::pack_global(kind, width, words)),
        }
    }

    fn pack_global(kind: Kind, width: usize, words: &[u64]) -> (Vec<u32>, Option<Vec<i64>>) {
        let entries = kind.entry_count();
        let mask = (1u64 << width) - 1;
        let per_long = 64 / width;
        let mut palette: Vec<u32> = Vec::new();
        let mut contents = [0u16; 4096];
        let mut last = u32::MAX;
        let mut written = 0u16;
        for (contents, &long) in contents[..entries].chunks_mut(per_long).zip(words) {
            let mut word = long;
            for content in contents {
                let value = (word & mask) as u32;
                word >>= width;
                if value != last {
                    last = value;
                    written = palette.iter().position(|&known| known == value).unwrap_or_else(|| {
                        palette.push(value);
                        palette.len() - 1
                    }) as u16;
                }
                *content = written;
            }
        }
        let bits = kind.disk_bits(palette.len());
        if bits == 0 {
            return (palette, None);
        }
        (palette, Some(pack_u16_to_i64(&contents[..entries], bits)))
    }

    pub fn counts<const N: usize>(&self, mut weigh: impl FnMut(u32) -> [u16; N]) -> [u16; N] {
        let mut totals = [0u16; N];
        let mut add = |weights: [u16; N], count: u16| {
            for (total, weight) in totals.iter_mut().zip(weights) {
                *total += weight * count;
            }
        };
        let palette = self.palette();
        if let Palette::Single(value) = palette {
            add(weigh(value), 4096);
            return totals;
        }
        let bits = usize::from(self.bits());
        let mask = (1u64 << bits) - 1;
        let per_long = 64 / bits;
        self.with_words(|words| {
            let mut occurrences = [0u16; 256];
            let mut remaining = 4096usize;
            for &long in words {
                let count = per_long.min(remaining);
                remaining -= count;
                let mut word = long;
                for _ in 0..count {
                    let id = (word & mask) as usize;
                    match palette {
                        Palette::Global => add(weigh(id as u32), 1),
                        _ => occurrences[id & 0xFF] += 1,
                    }
                    word >>= bits;
                }
            }
            if let Palette::Indirect(entries) = palette {
                for (id, &count) in occurrences.iter().enumerate().filter(|(_, count)| **count > 0) {
                    add(weigh(entries.get(id).unwrap_or(0)), count);
                }
            }
        });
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

fn write(data: &mut [u64], bits: u8, index: usize, value: u32) {
    let (long, shift) = locate(bits, index);
    let mask = ((1u64 << bits) - 1) << shift;
    let slot = &mut data[long];
    *slot = (*slot & !mask) | ((u64::from(value) << shift) & mask);
}

pub fn palette_entries(container: &Compound) -> Option<(&[Tag], Option<&[i64]>)> {
    Some((container.list("palette")?, container.long_array("data")))
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::{Container, Kind, Palette, ceil_log2};

    fn unpacked((palette, data): &(Vec<u32>, Option<Vec<i64>>), kind: Kind) -> Vec<u32> {
        let bits = usize::from(kind.disk_bits(palette.len()));
        (0..kind.entry_count())
            .map(|index| match data {
                None => palette[0],
                Some(data) => palette[(data[index / (64 / bits)] as u64 >> (index % (64 / bits) * bits) & ((1 << bits) - 1)) as usize],
            })
            .collect()
    }

    #[test]
    fn a_folded_section_reads_and_writes_like_a_flat_one() {
        let mut random = LegacyRandom::new(11);
        for round in 0..200 {
            let kind = [Kind::Blocks, Kind::Biomes, Kind::NoiseBiomes][round % 3];
            let kinds = 1 + random.next_int_bounded([12, 60, 700][round % 7 % 3]);
            let run = 1 + random.next_int_bounded(90);
            let mut container = Container::single(7);
            let mut values = vec![7; kind.entry_count()];
            let mut value = 0;
            for (index, kept) in values.iter_mut().enumerate() {
                if random.next_int_bounded(run) == 0 {
                    value = random.next_int_bounded(kinds) as u32;
                }
                assert_eq!(container.get_and_set(kind, 15, index, value), std::mem::replace(kept, value));
            }
            for _ in 0..3 {
                let flat = container.clone();
                container.compact();
                let mut folded = container.clone();
                drop(flat);
                folded.compact();
                for (index, &value) in values.iter().enumerate() {
                    assert_eq!(folded.get(index), value);
                }
                assert_eq!(folded.bits(), container.bits());
                assert_eq!(folded.pack(kind), container.pack(kind));
                container = folded;
                for _ in 0..random.next_int_bounded(20) {
                    let index = random.next_int_bounded(kind.entry_count() as i32) as usize;
                    let value = random.next_int_bounded(900) as u32;
                    assert_eq!(container.get_and_set(kind, 15, index, value), std::mem::replace(&mut values[index], value));
                }
            }
            let (palette, data) = container.pack(kind);
            let read = Container::unpack(kind, 15, palette, data.as_deref()).expect("a packed container loads");
            let mut unpacked = vec![0; kind.entry_count()];
            read.unpack_into(&mut unpacked);
            assert_eq!(unpacked, values);
        }
    }

    #[test]
    fn stray_bits_after_the_last_entry_are_not_saved() {
        let filled = (0..12).fold(0i64, |word, slot| word | 1 << (slot * 5));
        let palette: Vec<u32> = (0..20).collect();
        let container = Container::unpack(Kind::Blocks, 15, palette, Some(&[filled; 342])).expect("a whole section");
        let (palette, data) = container.pack(Kind::Blocks);
        assert_eq!((palette, data), (vec![1], None));
        let mut mixed = vec![filled; 342];
        mixed[..20].copy_from_slice(&std::array::from_fn::<i64, 20, _>(|id| id as i64));
        let container = Container::unpack(Kind::Blocks, 15, (0..20).collect(), Some(&mixed)).expect("a whole section");
        let (_, data) = container.pack(Kind::Blocks);
        let data = data.expect("several blocks");
        assert_eq!(data[341] as u64 >> 20, 0);
        assert_eq!(data[341], data[340] & 0xF_FFFF);
    }

    #[test]
    fn a_packed_palette_is_in_first_met_order() {
        let mut random = LegacyRandom::new(3);
        for round in 0..400 {
            let kind = if round % 3 == 0 { Kind::NoiseBiomes } else { Kind::Blocks };
            let kinds = 1 + random.next_int_bounded(40);
            let run = 1 + random.next_int_bounded(60);
            let mut container = Container::single(0);
            let mut value = 0;
            for index in 0..kind.entry_count() {
                if random.next_int_bounded(run) == 0 {
                    value = random.next_int_bounded(kinds) as u32;
                }
                container.get_and_set(kind, ceil_log2(1000), index, value);
            }
            let values: Vec<u32> = (0..kind.entry_count()).map(|index| container.get(index)).collect();
            let mut met: Vec<u32> = Vec::new();
            for value in &values {
                if !met.contains(value) {
                    met.push(*value);
                }
            }
            let packed = container.pack(kind);
            assert_eq!(packed.0, met);
            assert_eq!(packed.1.is_none(), met.len() == 1);
            assert_eq!(unpacked(&packed, kind), values);
            assert!(!matches!(container.palette(), Palette::Global) || kind.disk_bits(met.len()) > 3);
        }
    }
}
