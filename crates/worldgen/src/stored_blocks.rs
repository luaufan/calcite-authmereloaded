use calcite_data::BlockState;

use crate::biome::Biome;
use crate::block_biomes::BlockBiomes;
use crate::chunk::SECTION_BLOCKS;

pub enum UnpackedBlocks {
    Ids { palette: Vec<BlockState>, bits: u8, ids: Box<[u8; SECTION_BLOCKS]> },
    States(Box<[BlockState; SECTION_BLOCKS]>),
}

pub trait StoredSections: Send + Sync {
    fn block_state(&self, section: usize, index: usize) -> BlockState;
    fn blocks(&self, section: usize) -> UnpackedBlocks;
    fn biomes(&self, section: usize) -> BlockBiomes;
    fn visit_biomes(&self, section: usize, visit: &mut dyn FnMut(Biome));
}
