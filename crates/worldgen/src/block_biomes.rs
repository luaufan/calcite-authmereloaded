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

    fn register(&mut self, biome: Biome) -> u8 {
        if let Some(id) = self.palette.iter().position(|&known| known == biome) {
            return id as u8;
        }
        assert!(self.palette.len() < 1 << self.bits, "a sized biome section holds every biome it is given");
        self.palette.push(biome);
        (self.palette.len() - 1) as u8
    }

    pub(crate) fn set(&mut self, x: i32, y: i32, z: i32, biome: Biome) {
        let id = self.register(biome);
        if let Some(ids) = &mut self.ids {
            write_id(Arc::make_mut(ids), block_index(x, y, z), id);
        }
    }

    pub(crate) fn fill(&mut self, from: [i32; 3], to: [i32; 3], biome: Biome) {
        let id = self.register(biome);
        let Some(ids) = &mut self.ids else {
            return;
        };
        let ids = Arc::make_mut(ids);
        for z in from[2]..=to[2] {
            for y in from[1]..=to[1] {
                for x in from[0]..=to[0] {
                    write_id(ids, block_index(x, y, z), id);
                }
            }
        }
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
