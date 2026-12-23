use std::sync::Arc;

use calcite_data::BlockState;
use calcite_world::{Chunk, Container, ContainerKind, Palette, Section};
use calcite_worldgen::chunk::{NARROW_BITS, SECTION_BLOCKS};
use calcite_worldgen::{Biome, BlockBiomes, StoredSections, UnpackedBlocks};

pub(super) struct Kept(Arc<[Section]>);

impl Kept {
    pub(super) fn of(chunk: &Chunk) -> Arc<dyn StoredSections> {
        Arc::new(Kept(Arc::clone(&chunk.sections)))
    }
}

impl StoredSections for Kept {
    fn block_state(&self, section: usize, index: usize) -> BlockState {
        block_state(self.0[section].blocks.get(index))
    }

    fn blocks(&self, section: usize) -> UnpackedBlocks {
        let blocks = &self.0[section].blocks;
        let bits = blocks.bits();
        match blocks.palette() {
            Palette::Single(value) => UnpackedBlocks::Ids { palette: vec![block_state(value)], bits, ids: Box::new([0; SECTION_BLOCKS]) },
            Palette::Indirect(entries) if bits <= NARROW_BITS => {
                let mut ids = Box::new([0; SECTION_BLOCKS]);
                blocks.unpack_ids_into(&mut ids[..]);
                UnpackedBlocks::Ids { palette: entries.iter().map(block_state).collect(), bits, ids }
            }
            Palette::Indirect(_) | Palette::Global => UnpackedBlocks::States(Box::new(std::array::from_fn(|index| block_state(blocks.get(index))))),
        }
    }

    fn biomes(&self, section: usize) -> BlockBiomes {
        block_biomes(&self.0[section].biomes)
    }

    fn visit_biomes(&self, section: usize, visit: &mut dyn FnMut(Biome)) {
        let biomes = &self.0[section].biomes;
        match biomes.palette() {
            Palette::Single(value) => visit(value as Biome),
            Palette::Indirect(entries) => entries.iter().for_each(|value| visit(value as Biome)),
            Palette::Global => (0..ContainerKind::Biomes.entry_count()).for_each(|slot| visit(biomes.get(slot) as Biome)),
        }
    }
}

pub(super) fn holds_only_plain_air(section: &Section) -> bool {
    let air = u32::from(BlockState::AIR.id());
    match section.blocks.palette() {
        Palette::Single(value) => value == air,
        Palette::Indirect(entries) => entries.iter().all(|value| value == air),
        Palette::Global => false,
    }
}

fn block_biomes(container: &Container) -> BlockBiomes {
    match container.palette() {
        Palette::Single(value) => BlockBiomes::uniform(value as Biome),
        Palette::Indirect(entries) => {
            container.with_words(|words| BlockBiomes::from_packed(entries.iter().map(|value| value as Biome).collect(), container.bits(), words))
        }
        Palette::Global => {
            let mut palette: Vec<Biome> = Vec::new();
            for slot in 0..ContainerKind::Biomes.entry_count() {
                let biome = container.get(slot) as Biome;
                if !palette.contains(&biome) {
                    palette.push(biome);
                }
            }
            BlockBiomes::loaded(palette, container.bits(), |slot| container.get(slot) as Biome)
        }
    }
}

fn block_state(id: u32) -> BlockState {
    u16::try_from(id).ok().and_then(BlockState::from_id).unwrap_or(BlockState::AIR)
}
