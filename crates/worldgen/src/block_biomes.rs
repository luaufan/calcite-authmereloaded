use std::sync::Arc;

use crate::biome::Biome;
use crate::chunk::{SECTION_BLOCKS, block_index};

const NIBBLE_BITS: u8 = 4;

#[derive(Clone)]
pub struct BlockBiomes {
    palette: Vec<Biome>,
    bits: u8,
    ids: Option<Arc<[u8]>>,
}

impl BlockBiomes {
    pub fn uniform(biome: Biome) -> BlockBiomes {
        BlockBiomes { palette: vec![biome], bits: 0, ids: None }
    }

    pub fn sized(initial: Biome, bits: u8) -> BlockBiomes {
        BlockBiomes { palette: vec![initial], bits, ids: (bits > 0).then(|| zeroed(bits)) }
    }

    pub fn from_packed(palette: Vec<Biome>, bits: u8, data: &[u64]) -> BlockBiomes {
        let capacity = if bits <= NIBBLE_BITS { 1 << NIBBLE_BITS } else { usize::from(u8::MAX) + 1 };
        assert!(palette.len() <= capacity, "a section's biome palette fits its ids");
        if bits == 0 {
            return BlockBiomes { palette, bits, ids: None };
        }
        let width = usize::from(bits);
        let mask = (1u64 << width) - 1;
        let per_long = 64 / width;
        let max_id = (palette.len().saturating_sub(1)) as u8;
        if bits == NIBBLE_BITS {
            let mut bytes = Vec::with_capacity(SECTION_BLOCKS / 2);
            for &long in data.iter().take(SECTION_BLOCKS / 16) {
                bytes.extend_from_slice(&long.to_le_bytes());
            }
            bytes.resize(SECTION_BLOCKS / 2, 0);
            return BlockBiomes { palette, bits, ids: Some(Arc::from(bytes)) };
        }
        if bits == 1 {
            let mut bytes = vec![0u8; SECTION_BLOCKS / 2];
            let mut out = 0;
            for &long in data.iter().take(SECTION_BLOCKS / 64) {
                let mut word = long;
                for _ in 0..32 {
                    let lo = (word & 1) as u8;
                    let hi = ((word >> 1) & 1) as u8;
                    bytes[out] = lo.min(max_id) | (hi.min(max_id) << 4);
                    word >>= 2;
                    out += 1;
                }
            }
            return BlockBiomes { palette, bits, ids: Some(Arc::from(bytes)) };
        }
        if bits == 2 {
            let mut bytes = vec![0u8; SECTION_BLOCKS / 2];
            let mut out = 0;
            for &long in data.iter().take(SECTION_BLOCKS / 32) {
                let mut word = long;
                for _ in 0..16 {
                    let lo = (word & 3) as u8;
                    let hi = ((word >> 2) & 3) as u8;
                    bytes[out] = lo.min(max_id) | (hi.min(max_id) << 4);
                    word >>= 4;
                    out += 1;
                }
            }
            return BlockBiomes { palette, bits, ids: Some(Arc::from(bytes)) };
        }
        if bits <= NIBBLE_BITS {
            let mut bytes = vec![0u8; SECTION_BLOCKS / 2];
            let mut index = 0;
            for &long in data {
                let count = per_long.min(SECTION_BLOCKS - index);
                let mut word = long;
                for _ in 0..count {
                    let id = ((word & mask) as u8).min(max_id);
                    word >>= width;
                    let shift = 4 * (index & 1);
                    bytes[index >> 1] |= id << shift;
                    index += 1;
                }
            }
            return BlockBiomes { palette, bits, ids: Some(Arc::from(bytes)) };
        }
        let mut bytes = vec![0u8; SECTION_BLOCKS];
        let mut index = 0;
        for &long in data {
            let count = per_long.min(SECTION_BLOCKS - index);
            let mut word = long;
            for _ in 0..count {
                bytes[index] = ((word & mask) as u8).min(max_id);
                word >>= width;
                index += 1;
            }
        }
        BlockBiomes { palette, bits, ids: Some(Arc::from(bytes)) }
    }

    pub fn loaded(palette: Vec<Biome>, bits: u8, biome: impl Fn(usize) -> Biome) -> BlockBiomes {
        let capacity = if bits <= NIBBLE_BITS { 1 << NIBBLE_BITS } else { usize::from(u8::MAX) + 1 };
        assert!(palette.len() <= capacity, "a section's biome palette fits its ids");
        let mut loaded = BlockBiomes { palette, bits, ids: (bits > 0).then(|| zeroed(bits)) };
        if let Some(ids) = &mut loaded.ids {
            let ids = Arc::get_mut(ids).expect("new ids are not shared");
            let mut last = (loaded.palette[0], 0);
            for index in 0..SECTION_BLOCKS {
                let wanted = biome(index);
                if wanted != last.0 {
                    let id = loaded.palette.iter().position(|&known| known == wanted).expect("a loaded section's palette holds its biomes");
                    last = (wanted, id as u8);
                }
                write_id(ids, index, last.1);
            }
        }
        loaded
    }

    pub fn palette(&self) -> &[Biome] {
        &self.palette
    }

    pub fn bits(&self) -> u8 {
        self.bits
    }

    pub fn id(&self, index: usize) -> usize {
        self.ids.as_ref().map_or(0, |ids| usize::from(read_id(ids, index)))
    }

    pub fn at(&self, index: usize) -> Biome {
        self.palette[self.id(index)]
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Biome {
        self.at(block_index(x, y, z))
    }

    pub(crate) fn builder(initial: Biome, bits: u8) -> BlockBiomesBuilder {
        let len = if bits == 0 {
            0
        } else if bits <= NIBBLE_BITS {
            SECTION_BLOCKS / 2
        } else {
            SECTION_BLOCKS
        };
        let mut palette = Vec::with_capacity(1 << bits.min(6));
        palette.push(initial);
        BlockBiomesBuilder { palette, bits, ids: vec![0u8; len] }
    }
}

pub(crate) struct BlockBiomesBuilder {
    palette: Vec<Biome>,
    bits: u8,
    ids: Vec<u8>,
}

impl BlockBiomesBuilder {
    #[inline]
    pub(crate) fn register(&mut self, biome: Biome) -> u8 {
        if let Some(id) = self.palette.iter().position(|&known| known == biome) {
            return id as u8;
        }
        assert!(self.palette.len() < 1 << self.bits, "a sized biome section holds every biome it is given");
        self.palette.push(biome);
        (self.palette.len() - 1) as u8
    }

    #[inline(always)]
    pub(crate) fn set_id(&mut self, x: i32, y: i32, z: i32, id: u8) {
        if !self.ids.is_empty() {
            write_id(&mut self.ids, block_index(x, y, z), id);
        }
    }

    pub(crate) fn fill_id(&mut self, from: [i32; 3], to: [i32; 3], id: u8) {
        if self.ids.is_empty() {
            return;
        }
        let wide = self.ids.len() == SECTION_BLOCKS;
        let x0 = from[0];
        let x1 = to[0];
        if wide {
            for y in from[1]..=to[1] {
                let y_base = ((y & 15) << 8) as usize;
                for z in from[2]..=to[2] {
                    let row = y_base | (((z & 15) << 4) as usize);
                    self.ids[row + x0 as usize..=row + x1 as usize].fill(id);
                }
            }
            return;
        }
        let pair = id | (id << 4);
        let aligned = (x0 & 1) == 0 && (x1 & 1) == 1;
        for y in from[1]..=to[1] {
            let y_base = ((y & 15) << 7) as usize;
            for z in from[2]..=to[2] {
                let row = y_base | (((z & 15) << 3) as usize);
                if aligned {
                    self.ids[row + (x0 as usize >> 1)..=row + (x1 as usize >> 1)].fill(pair);
                } else {
                    for x in x0..=x1 {
                        write_id(&mut self.ids, block_index(x, y, z), id);
                    }
                }
            }
        }
    }

    pub(crate) fn finish(self) -> BlockBiomes {
        let ids = (!self.ids.is_empty()).then(|| Arc::from(self.ids));
        BlockBiomes { palette: self.palette, bits: self.bits, ids }
    }
}

fn zeroed(bits: u8) -> Arc<[u8]> {
    let len = if bits <= NIBBLE_BITS { SECTION_BLOCKS / 2 } else { SECTION_BLOCKS };
    std::iter::repeat_n(0, len).collect()
}

fn read_id(ids: &[u8], index: usize) -> u8 {
    if ids.len() == SECTION_BLOCKS {
        ids[index]
    } else {
        ids[index >> 1] >> (4 * (index & 1)) & 15
    }
}

fn write_id(ids: &mut [u8], index: usize, id: u8) {
    if ids.len() == SECTION_BLOCKS {
        ids[index] = id;
    } else {
        let shift = 4 * (index & 1);
        let byte = &mut ids[index >> 1];
        *byte = *byte & !(15 << shift) | id << shift;
    }
}
