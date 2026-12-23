use std::sync::Arc;

use calcite_data::BlockState;

use crate::chunk::{Chunk, HeightmapKind, Section, biome_registry, state as state_of, weights};
use crate::container::{Container, Kind, Palette, ceil_log2};

const LAYER_BLOCKS: u16 = 256;

impl Section {
    pub fn set_block(&mut self, [x, y, z]: [usize; 3], state: BlockState) -> BlockState {
        let index = ((y << 4 | z) << 4) | x;
        let global_bits = ceil_log2(BlockState::count());
        let bits_before = self.blocks.bits();
        let old = self
            .blocks
            .get_and_set(Kind::Blocks, global_bits, index, u32::from(state.id()));
        self.ticking_ids.placed(&self.blocks, bits_before, index, state);
        let old = state_of(old);
        let [non_air, fluids, ticking_blocks, ticking_fluids, odd_shapes, inside_effects, comparators] = weights(old);
        self.non_air -= non_air;
        self.fluids -= fluids;
        self.ticking_blocks -= ticking_blocks;
        self.ticking_fluids -= ticking_fluids;
        self.odd_shapes -= odd_shapes;
        self.inside_effects -= inside_effects;
        self.comparators -= comparators;
        let [non_air, fluids, ticking_blocks, ticking_fluids, odd_shapes, inside_effects, comparators] = weights(state);
        self.non_air += non_air;
        self.fluids += fluids;
        self.ticking_blocks += ticking_blocks;
        self.ticking_fluids += ticking_fluids;
        self.odd_shapes += odd_shapes;
        self.inside_effects += inside_effects;
        self.comparators += comparators;
        self.forget_ticking_cells();
        old
    }

    pub fn fill_layer(&mut self, y: usize, state: BlockState) {
        let indices = y << 8..(y + 1) << 8;
        let removed = match self.blocks.palette() {
            Palette::Single(value) => weights(state_of(value)).map(|weight| weight * LAYER_BLOCKS),
            _ => indices.clone().map(|index| weights(state_of(self.blocks.get(index)))).fold([0; 7], |sum, weight| [0, 1, 2, 3, 4, 5, 6].map(|field| sum[field] + weight[field])),
        };
        let bits_before = self.blocks.bits();
        self.blocks.fill(Kind::Blocks, ceil_log2(BlockState::count()), indices, u32::from(state.id()));
        self.ticking_ids.layer_placed(&self.blocks, bits_before, y, state);
        let added = weights(state).map(|weight| weight * LAYER_BLOCKS);
        let counts = [&mut self.non_air, &mut self.fluids, &mut self.ticking_blocks, &mut self.ticking_fluids, &mut self.odd_shapes, &mut self.inside_effects, &mut self.comparators];
        for (field, count) in counts.into_iter().enumerate() {
            *count = *count - removed[field] + added[field];
        }
        self.forget_ticking_cells();
    }

    fn forget_ticking_cells(&mut self) {
        if self.ticking_blocks == 0 {
            self.ticking_ids.cells = 0;
        }
    }
}

impl Chunk {
    pub fn fill_biomes(&mut self, mut resolve: impl FnMut([i32; 3], u32) -> u32) {
        let global_bits = ceil_log2(biome_registry().len());
        let [min_x, min_z] = [self.x << 4, self.z << 4];
        let min_section = self.min_y >> 4;
        for (offset, section) in Arc::make_mut(&mut self.sections).iter_mut().enumerate() {
            let min_y = (min_section + offset as i32) << 4;
            let first = match section.biomes.palette() {
                Palette::Single(value) => value,
                Palette::Indirect(entries) => entries.iter().next().unwrap_or(0),
                Palette::Global => 0,
            };
            let mut fresh = Container::single(first);
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let index = (((y << 4) | z) << 4) | x;
                        let current = section.biomes.get(index);
                        let block = [min_x + x as i32, min_y + y as i32, min_z + z as i32];
                        fresh.get_and_set(Kind::Biomes, global_bits, index, resolve(block, current));
                    }
                }
            }
            section.biomes = fresh;
        }
    }
}

impl HeightmapKind {
    fn is_opaque(self, state: BlockState) -> bool {
        match self {
            HeightmapKind::WorldSurface => !state.is_air(),
            HeightmapKind::OceanFloor => state.blocks_motion_in_heightmap(),
            HeightmapKind::MotionBlocking => state.blocks_motion_in_heightmap() || state.has_fluid(),
            HeightmapKind::MotionBlockingNoLeaves => {
                state.blocks_motion_in_heightmap_no_leaves() || state.has_fluid()
            }
        }
    }
}

pub struct SetBlock {
    pub old: BlockState,
    pub emptiness_changed: bool,
}

impl Chunk {
    pub fn compact(&mut self) {
        for section in Arc::get_mut(&mut self.sections).into_iter().flatten() {
            section.blocks.compact();
            section.biomes.compact();
        }
    }

    pub fn section_index(&self, y: i32) -> Option<usize> {
        usize::try_from((y - self.min_y) >> 4)
            .ok()
            .filter(|&index| index < self.sections.len())
    }

    pub fn set_block(&mut self, x: usize, y: i32, z: usize, state: BlockState) -> Option<SetBlock> {
        let index = self.section_index(y)?;
        let was_empty = self.sections[index].has_only_air();
        if was_empty && state.is_air() {
            return None;
        }
        let section = &mut Arc::make_mut(&mut self.sections)[index];
        let old = section.set_block([x, (y & 15) as usize, z], state);
        if old == state {
            return None;
        }
        let emptiness_changed = was_empty != section.has_only_air();
        for kind in HeightmapKind::ALL {
            self.update_heightmap(kind, x, y, z, state);
        }
        Some(SetBlock {
            old,
            emptiness_changed,
        })
    }

    pub fn fill_layer(&mut self, y: i32, state: BlockState) {
        let Some(index) = self.section_index(y) else {
            return;
        };
        Arc::make_mut(&mut self.sections)[index].fill_layer((y & 15) as usize, state);
    }

    fn update_heightmap(&mut self, kind: HeightmapKind, x: usize, y: i32, z: usize, state: BlockState) {
        let first_available = self.height(kind, x, z) + 1;
        if y <= first_available - 2 {
            return;
        }
        if kind.is_opaque(state) {
            if y >= first_available {
                self.set_height(kind, x, z, y + 1);
            }
            return;
        }
        if first_available - 1 != y {
            return;
        }
        let height = (self.min_y..y)
            .rev()
            .find(|&below| kind.is_opaque(self.block(x, below, z)))
            .map_or(self.min_y, |below| below + 1);
        self.set_height(kind, x, z, height);
    }

    fn set_height(&mut self, kind: HeightmapKind, x: usize, z: usize, height: i32) {
        let packing = self.height_packing();
        packing.set(Arc::make_mut(&mut self.heightmaps[kind as usize]), x + z * 16, (height - self.min_y) as u64);
    }
}
