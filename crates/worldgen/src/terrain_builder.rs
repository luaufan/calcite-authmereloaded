use std::sync::OnceLock;

use calcite_data::{Block, BlockState};
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::base_column::NoiseColumn;
use crate::biome::{Biome, biome};
use crate::biome_manager::BiomeMask;
use crate::carver::CarvingMask;
use crate::chunk::ProtoChunk;
use crate::context::SamplerContext;
use crate::material::{Context, state};
use crate::mth::floor;
use calcite_math::java_min;
use crate::random_state::RandomState;
use crate::tags::BlockTag;
use crate::temperature::melts_iceberg_slightly;
use crate::terrain::NoiseTerrain;
use crate::volume::Volume;

const BADLANDS_PILLAR_BASE: f64 = 64.0;
const UNCARVABLE: &str = "minecraft:uncarvable";

struct Known {
    eroded_badlands: Biome,
    frozen_ocean: Biome,
    deep_frozen_ocean: Biome,
    water: Block,
    dirt: Block,
    snow_block: BlockState,
    packed_ice: BlockState,
    uncarvable: BlockTag,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| Known {
        eroded_badlands: biome("minecraft:eroded_badlands"),
        frozen_ocean: biome("minecraft:frozen_ocean"),
        deep_frozen_ocean: biome("minecraft:deep_frozen_ocean"),
        water: state("minecraft:water").block(),
        dirt: state("minecraft:dirt").block(),
        snow_block: state("minecraft:snow_block"),
        packed_ice: state("minecraft:packed_ice"),
        uncarvable: BlockTag::load(UNCARVABLE),
    })
}

struct Carved<'m> {
    mask: Option<&'m CarvingMask>,
    x: i32,
    z: i32,
}

impl Carved<'_> {
    #[inline(always)]
    fn at(&self, y: i32) -> bool {
        self.mask.is_some_and(|mask| mask.is_carved(self.x, y, self.z))
    }

    #[inline(always)]
    fn highest_in(&self, y_low: i32, y_high: i32) -> Option<i32> {
        self.mask.and_then(|mask| mask.highest_carved_in(self.x, self.z, y_low, y_high))
    }
}

pub(crate) struct TerrainBuilder<'r, 'c> {
    state: &'r RandomState,
    context: Context<'r, 'c>,
}

impl<'r, 'c> TerrainBuilder<'r, 'c> {
    pub(crate) fn new(state: &'r RandomState, samplers: &'r mut SamplerContext<'c>, expected: Volume, chunk: &ProtoChunk) -> TerrainBuilder<'r, 'c> {
        let mut possible = BiomeMask::empty();
        chunk.add_possible_biomes(&mut possible);
        let context = Context::new(state.materials(), state, samplers, chunk.biome_view(), expected, Some(&possible));
        TerrainBuilder { state, context }
    }

    pub(crate) fn fill_chunk(mut self, terrain: &mut NoiseTerrain, chunk: &mut ProtoChunk, mask: Option<&CarvingMask>) {
        let known = known();
        let volume = terrain.volume;
        let mut column = NoiseColumn::new(volume.min_y, volume.size_y as usize);
        for x in 0..volume.size_x {
            let block_x = volume.block_x(x);
            for z in 0..volume.size_z {
                let block_z = volume.block_z(z);
                terrain.prepare_column(self.state, self.context.samplers(), x, z, &mut column);
                let initial_height = column.top_block_y() + 1;
                let surface_biome = chunk.biome(block_x, initial_height, block_z);
                if surface_biome == known.eroded_badlands {
                    self.extend_eroded_badlands(&mut column, block_x, block_z);
                }
                let carved = Carved { mask, x, z };
                self.fill_column(chunk, &column, [block_x, block_z], &carved, terrain);
                if surface_biome == known.frozen_ocean || surface_biome == known.deep_frozen_ocean {
                    let min_surface = self.context.min_surface_level();
                    self.extend_frozen_ocean(chunk, &carved, (min_surface, surface_biome), [block_x, block_z], initial_height);
                }
            }
        }
    }

    fn fill_column(&mut self, chunk: &mut ProtoChunk, column: &NoiseColumn, [block_x, block_z]: [i32; 2], carved: &Carved, terrain: &mut NoiseTerrain) {
        let known = known();
        let (min_y, max_y) = (chunk.generation_min_y(), chunk.generation_max_y());
        self.context.update_xz(block_x, block_z, column.gradient[0], column.gradient[1]);
        let mut solid_above = 0;
        let mut fluid_height = i32::MIN;
        let mut next_ceiling = i32::MAX;
        let mut carved_top = false;
        let mut span: Option<(i32, Option<BlockState>)> = None;
        let mut pending: Option<(BlockState, i32, i32)> = None;
        let mut index = column.top_index;
        while index >= 0 {
            let block_y = column.min_y + index;
            let in_range = block_y >= min_y && block_y <= max_y;
            let is_carved = carved.at(block_y);
            match column.blocks[index as usize] {
                Some(BlockState::AIR) => {
                    span = None;
                    solid_above = 0;
                    fluid_height = i32::MIN;
                    carved_top &= is_carved;
                }
                Some(fluid) => {
                    span = None;
                    if fluid_height == i32::MIN {
                        fluid_height = block_y + 1;
                    }
                    if in_range {
                        if let Some((state, y_low, y_high)) = pending
                            && state == fluid
                            && y_low == block_y + 1
                        {
                            pending = Some((state, block_y, y_high));
                        } else {
                            flush_pending(chunk, block_x, block_z, &mut pending);
                            pending = Some((fluid, block_y, block_y));
                        }
                        if column.fluid_updates[index as usize] {
                            chunk.mark_for_post_processing(block_x, block_y, block_z);
                        }
                    }
                    carved_top &= is_carved;
                }
                None => {
                    if index <= next_ceiling {
                        next_ceiling = column.ceiling_below(index);
                    }
                    solid_above += 1;
                    if !in_range {
                        index -= 1;
                        continue;
                    }
                    let solid_below = index - next_ceiling + 1;
                    let bottom_y = column.min_y + next_ceiling.max(0);
                    let (mut block, span_low) = match span {
                        Some((low, block)) if block_y >= low => (block, low),
                        _ => {
                            self.context.update_y((solid_above, solid_below), fluid_height, [block_y, bottom_y]);
                            let (block, low) = self.context.apply_span();
                            span = Some((low, block));
                            (block, low)
                        }
                    };
                    if !is_carved && !carved_top {
                        let run_low_y = span_low.max(min_y).max(column.min_y + next_ceiling + 1);
                        if run_low_y < block_y && block.is_none_or(|b| !b.has_fluid()) {
                            let safe_low_y = match carved.highest_in(run_low_y, block_y - 1) {
                                Some(carved_y) => carved_y + 1,
                                None => run_low_y,
                            };
                            if safe_low_y < block_y {
                                if let Some(block) = block {
                                    if let Some((state, y_low, y_high)) = pending
                                        && state == block
                                        && y_low == block_y + 1
                                    {
                                        pending = Some((state, safe_low_y, y_high));
                                    } else {
                                        flush_pending(chunk, block_x, block_z, &mut pending);
                                        pending = Some((block, safe_low_y, block_y));
                                    }
                                }
                                let extra = block_y - safe_low_y;
                                solid_above += extra;
                                index -= extra + 1;
                                continue;
                            }
                        }
                    }
                    if is_carved && block.is_none_or(|block| !known.uncarvable.contains(block.block())) {
                        let position = [block_x, block_y, block_z];
                        match terrain.aquifer.compute_substance(self.state, self.context.samplers(), position, 0.0) {
                            Some(BlockState::AIR) => {
                                carved_top |= solid_above == 1;
                                index -= 1;
                                continue;
                            }
                            Some(fluid) => {
                                carved_top |= solid_above == 1;
                                flush_pending(chunk, block_x, block_z, &mut pending);
                                chunk.set_block_state(block_x, block_y, block_z, fluid);
                                if terrain.aquifer.should_schedule_fluid_update() {
                                    chunk.mark_for_post_processing(block_x, block_y, block_z);
                                }
                                index -= 1;
                                continue;
                            }
                            None => {}
                        }
                    }
                    if carved_top {
                        if block.is_some_and(|block| block.block() == known.dirt) {
                            self.context.update_y((1, solid_below), fluid_height, [block_y, bottom_y]);
                            block = self.context.apply_span().0;
                        }
                        carved_top = false;
                    }
                    if let Some(block) = block {
                        if let Some((state, y_low, y_high)) = pending
                            && state == block
                            && y_low == block_y + 1
                        {
                            pending = Some((state, block_y, y_high));
                        } else {
                            flush_pending(chunk, block_x, block_z, &mut pending);
                            pending = Some((block, block_y, block_y));
                        }
                        if block.has_fluid() {
                            chunk.mark_for_post_processing(block_x, block_y, block_z);
                        }
                    }
                }
            }
            index -= 1;
        }
        flush_pending(chunk, block_x, block_z, &mut pending);
    }

    fn extend_eroded_badlands(&self, column: &mut NoiseColumn, block_x: i32, block_z: i32) {
        let noises = &self.context.system.extensions;
        let (x, z) = (f64::from(block_x), f64::from(block_z));
        let surface = (f64::from(noises.badlands_surface.get(x, 0.0, z)) * 8.25).abs();
        let pillar = f64::from(noises.badlands_pillar.get(x * 0.2, 0.0, z * 0.2) * 15.0);
        let buffer = java_min(surface, pillar);
        if buffer <= 0.0 {
            return;
        }
        let floor_height = (f64::from(noises.badlands_pillar_roof.get(x * 0.75, 0.0, z * 0.75)) * 1.5).abs();
        let top = BADLANDS_PILLAR_BASE + java_min(buffer * buffer * 2.5, (floor_height * 50.0).ceil() + 24.0);
        let start_y = floor(top).min(column.max_y());
        if column.top_block_y() + 1 > start_y {
            return;
        }
        for y in (column.min_y()..=start_y).rev() {
            match column.block(y) {
                None => break,
                Some(block) if block.block() == known().water => return,
                Some(_) => {}
            }
        }
        let mut y = start_y;
        while y >= column.min_y() && column.is_empty(y) {
            column.set_solid(y);
            y -= 1;
        }
    }

    fn extend_frozen_ocean(
        &self,
        chunk: &mut ProtoChunk,
        carved: &Carved,
        (min_surface, surface_biome): (i32, Biome),
        [block_x, block_z]: [i32; 2],
        height: i32,
    ) {
        let known = known();
        let system = self.context.system;
        let noises = &system.extensions;
        let (x, z) = (f64::from(block_x), f64::from(block_z));
        let surface = (f64::from(noises.iceberg_surface.get(x, 0.0, z)) * 8.25).abs();
        let pillar = f64::from(noises.iceberg_pillar.get(x * 1.28, 0.0, z * 1.28) * 15.0);
        let iceberg = java_min(surface, pillar);
        if iceberg <= 1.8 {
            return;
        }
        let roof = (f64::from(noises.iceberg_pillar_roof.get(x * 1.17, 0.0, z * 1.17)) * 1.5).abs();
        let mut top = java_min(iceberg * iceberg * 1.2, (roof * 40.0).ceil() + 14.0);
        let sea_level = system.sea_level;
        if melts_iceberg_slightly(surface_biome, [block_x, sea_level, block_z], sea_level) {
            top -= 2.0;
        }
        if top <= 2.0 {
            return;
        }
        let bottom = f64::from(sea_level) - top - 7.0;
        top += f64::from(sea_level);
        let (top, bottom) = (top as i32, bottom as i32);
        let mut random = system.noise_random.at(block_x, 0, block_z);
        let max_snow_depth = 2 + random.next_int_bounded(4);
        let min_snow_height = sea_level + 18 + random.next_int_bounded(10);
        let mut snow_depth = 0;
        let (min_y, max_y) = (chunk.generation_min_y(), chunk.generation_max_y());
        for y in (min_surface..=height.max(top + 1)).rev() {
            let old = chunk.block_state(block_x, y, block_z);
            let replace = (old.is_air() && y < top && random.next_double() > 0.01)
                || (old.block() == known.water && y > bottom && y < sea_level && random.next_double() > 0.15);
            if !replace {
                continue;
            }
            let block = if snow_depth <= max_snow_depth && y > min_snow_height {
                snow_depth += 1;
                known.snow_block
            } else {
                known.packed_ice
            };
            if y >= min_y && y <= max_y && !carved.at(y) {
                chunk.set_block_state(block_x, y, block_z, block);
                if block.has_fluid() {
                    chunk.mark_for_post_processing(block_x, y, block_z);
                }
            }
        }
    }
}

#[inline(always)]
fn flush_pending(chunk: &mut ProtoChunk, block_x: i32, block_z: i32, pending: &mut Option<(BlockState, i32, i32)>) {
    if let Some((state, y_low, y_high)) = pending.take() {
        if y_low == y_high {
            chunk.set_block_state(block_x, y_low, block_z, state);
        } else {
            chunk.set_column_run(block_x, block_z, y_low, y_high, state);
        }
    }
}
