
use calcite_data::BlockState;

use crate::key_hasher::FastMap;
use crate::aquifer::{Aquifer, FluidPicker};
use crate::base_column::NoiseColumn;
use crate::biome::{Biome, BiomeSource};
use crate::blending::{BlendOutput, Blender};
use crate::carver::{self, CarvingMask};
use crate::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use crate::climate::LastResult;
use crate::context::{Buffer, ContextSampler, SamplerContext};
use crate::definition::SettingsDef;
use crate::providers::GeneratorShape;
use crate::random_state::RandomState;
use crate::retrogen::finish_terrain;
use crate::terrain_builder::TerrainBuilder;
use crate::volume::Volume;

pub struct NoiseGenerator {
    settings: &'static SettingsDef,
    pub(crate) fluid_picker: FluidPicker,
}

pub struct NoiseChunk<'c> {
    pub(crate) state: &'c RandomState,
    pub(crate) samplers: SamplerContext<'c>,
    pub(crate) terrain: NoiseTerrain,
}

pub(crate) struct NoiseTerrain {
    pub(crate) volume: Volume,
    pub(crate) aquifer: Aquifer,
    density: Buffer,
    max_active_y: i32,
    column_max_ys: Vec<i32>,
}

impl Drop for NoiseChunk<'_> {
    fn drop(&mut self) {
        self.samplers.give(std::mem::take(&mut self.terrain.density));
        self.state.release_context(std::mem::take(&mut self.samplers));
    }
}

impl NoiseChunk<'_> {
    pub fn volume(&self) -> &Volume {
        &self.terrain.volume
    }

    pub fn prepare_column(&mut self, x: i32, z: i32, column: &mut NoiseColumn) {
        self.terrain.prepare_column(self.state, &mut self.samplers, x, z, column);
    }
}

impl NoiseTerrain {
    fn column_max_y(&self, x: i32, z: i32) -> i32 {
        self.column_max_ys[(x + z * self.volume.size_x) as usize]
    }

    pub(crate) fn volume_with_blocks(&self) -> Volume {
        let max_index = self.column_max_ys.iter().copied().max().unwrap_or(i32::MIN);
        let max_block_y = self.volume.block_y(max_index);
        let volume = &self.volume;
        Volume::blocks([volume.size_x, (max_block_y - volume.min_y + 1).max(1), volume.size_z], [volume.min_x, volume.min_y, volume.min_z])
    }

    fn find_column_max_y(&mut self, state: &RandomState, samplers: &mut SamplerContext, x: i32, z: i32) -> i32 {
        let base = self.volume.index(x, 0, z);
        let size_y = self.volume.size_y;
        let block_x = self.volume.block_x(x);
        let block_z = self.volume.block_z(z);
        let min_y = self.volume.min_y;
        let step_y = self.volume.step_y;
        let air_above_y = self.aquifer.air_above_y();
        let col = &self.density[base..base + size_y as usize];
        let mut y = self.max_active_y;
        while y >= 0 {
            let block_y = min_y.wrapping_add(y.wrapping_mul(step_y));
            if block_y <= air_above_y {
                break;
            }
            if col[y as usize] > 0.0 {
                return y;
            }
            y -= 1;
        }
        while y >= 0 {
            let density = f64::from(col[y as usize]);
            if density > 0.0 {
                return y;
            }
            let block_y = min_y.wrapping_add(y.wrapping_mul(step_y));
            if self.aquifer.compute_substance(state, samplers, [block_x, block_y, block_z], density) != Some(BlockState::AIR) {
                return y;
            }
            y -= 1;
        }
        -1
    }

    pub(crate) fn prepare_column(&mut self, state: &RandomState, samplers: &mut SamplerContext, x: i32, z: i32, column: &mut NoiseColumn) {
        let max_index = self.column_max_y(x, z);
        let old_top = column.top_index;
        if old_top > max_index {
            let from = (max_index + 1).max(0) as usize;
            let to = old_top as usize;
            column.blocks[from..=to].fill(Some(BlockState::AIR));
            column.fluid_updates[from..=to].fill(false);
        }
        column.top_index = max_index;
        let (size_x, size_z) = (self.volume.size_x, self.volume.size_z);
        column.gradient = [
            self.column_max_y((x + 1).min(size_x - 1), z) - self.column_max_y((x - 1).max(0), z),
            self.column_max_y(x, (z + 1).min(size_z - 1)) - self.column_max_y(x, (z - 1).max(0)),
        ];
        if max_index < 0 {
            return;
        }
        let base = self.volume.index(x, 0, z);
        let block_x = self.volume.block_x(x);
        let block_z = self.volume.block_z(z);
        let min_y = self.volume.min_y;
        let step_y = self.volume.step_y;
        let len = (max_index + 1) as usize;
        self.aquifer.fill_column(
            state,
            samplers,
            [block_x, min_y, block_z],
            step_y,
            &self.density[base..base + len],
            &mut column.blocks[..len],
            &mut column.fluid_updates[..len],
        );
    }
}

impl NoiseGenerator {
    pub fn new(settings: &'static SettingsDef) -> NoiseGenerator {
        NoiseGenerator { settings, fluid_picker: FluidPicker::new(settings.sea_level, settings.default_fluid) }
    }

    pub fn settings(&self) -> &'static SettingsDef {
        self.settings
    }

    pub fn noise_volume(&self, chunk: &ProtoChunk) -> Option<Volume> {
        let min_y = self.settings.min_y.max(chunk.generation_min_y());
        let height = (self.settings.min_y + self.settings.height).min(chunk.generation_max_y() + 1) - min_y;
        if height <= 0 {
            return None;
        }
        Some(Volume::blocks([16, height, 16], [chunk.min_block_x(), min_y, chunk.min_block_z()]))
    }

    pub(crate) fn noise_chunk_in<'c>(
        &self,
        state: &'c RandomState,
        volume: Volume,
        beardifier: Option<&'c dyn ContextSampler>,
        blending: Option<&'c BlendOutput<'c>>,
    ) -> NoiseChunk<'c> {
        let mut samplers = state.cached_context();
        samplers.set_allow_skip_cache(true);
        if let Some(beardifier) = beardifier {
            samplers.set_beardifier(beardifier);
        }
        if let Some(blending) = blending {
            samplers.set_blending(blending.blender, &blending.alpha, &blending.offset);
        }
        let aquifer = Aquifer::new(state, &mut samplers, self.fluid_picker, &volume);
        let mut density = samplers.take(volume.len());
        let max_active_y = sample_final_density_slabs(state, &mut samplers, &aquifer, &volume, &mut density);
        let mut terrain = NoiseTerrain {
            volume,
            aquifer,
            density,
            max_active_y,
            column_max_ys: vec![0; (volume.size_x * volume.size_z) as usize],
        };
        for x in 0..volume.size_x {
            for z in 0..volume.size_z {
                let max_y = terrain.find_column_max_y(state, &mut samplers, x, z);
                terrain.column_max_ys[(x + z * volume.size_x) as usize] = max_y;
            }
        }
        NoiseChunk { state, samplers, terrain }
    }

    pub fn build_terrain(
        &self,
        state: &RandomState,
        (source, last, carver_biomes): (&BiomeSource, &mut LastResult, &mut CarverBiomes),
        (beardifier, blender): (Option<&dyn ContextSampler>, Option<&Blender>),
        chunk: &mut ProtoChunk,
    ) {
        if let Some(volume) = self.noise_volume(chunk) {
            let blending = blender.map(|blender| BlendOutput::new(blender, &volume));
            let mut noise = self.noise_chunk_in(state, volume, beardifier, blending.as_ref());
            let mask = self.carving_mask(state, (source, last, carver_biomes), blender, chunk);
            let NoiseChunk { samplers, terrain, .. } = &mut noise;
            TerrainBuilder::new(state, samplers, terrain.volume_with_blocks(), chunk).fill_chunk(terrain, chunk, mask.as_ref());
        }
        finish_terrain(chunk);
        chunk.prime_heightmaps(&HeightmapKind::FINAL);
        chunk.copy_heightmap(HeightmapKind::WorldSurface, HeightmapKind::WorldSurfaceWg);
        chunk.copy_heightmap(HeightmapKind::OceanFloor, HeightmapKind::OceanFloorWg);
        chunk.set_status(ChunkStatus::Terrain);
    }

    fn carving_mask(
        &self,
        state: &RandomState,
        (source, last, carver_biomes): (&BiomeSource, &mut LastResult, &mut CarverBiomes),
        blender: Option<&Blender>,
        chunk: &ProtoChunk,
    ) -> Option<CarvingMask> {
        let anchors = state.anchors();
        let protected = if chunk.is_upgrading() { 0 } else { carver::PROTECTED_BLOCKS_ON_TOP };
        let min_y = anchors.min_y.max(chunk.generation_min_y()) + 1;
        let max_y = (anchors.min_y + anchors.depth - 1).min(chunk.generation_max_y()) - protected;
        let mut carver_biome = |quart: [i32; 3]| {
            *carver_biomes.0.entry([quart[0] >> 2, quart[2] >> 2]).or_insert_with(|| source.noise_biome(state, quart, last))
        };
        let mut mask = carver::carve(state.seed(), &anchors, [min_y, max_y], &mut carver_biome, [chunk.x(), chunk.z()]);
        if let Some(filter) = blender.and_then(Blender::carving_filter) {
            mask.apply_filter(|x, y, z| filter.test(x, y, z));
        }
        (!mask.is_empty()).then_some(mask)
    }

    pub fn shape(&self) -> GeneratorShape {
        GeneratorShape {
            min_y: self.settings.min_y,
            height: self.settings.height,
            sea_level: self.settings.sea_level,
            legacy_random_source: self.settings.legacy_random_source,
        }
    }
}

#[derive(Default)]
pub struct CarverBiomes(FastMap<[i32; 2], Biome>);

const DENSITY_SLAB_Y: i32 = 64;

fn sample_final_density_slabs(
    state: &RandomState,
    samplers: &mut SamplerContext,
    aquifer: &Aquifer,
    volume: &Volume,
    density: &mut [f32],
) -> i32 {
    let final_density = state.final_density();
    if volume.step_y != 1 || volume.size_y <= DENSITY_SLAB_Y {
        state.sample_volume(samplers, final_density, density, volume);
        return volume.size_y - 1;
    }
    let air_above_y = aquifer.air_above_y();
    let cols = (volume.size_x * volume.size_z) as usize;
    let total_y = volume.size_y as usize;
    let mut max_active_y = -1;
    let mut slab_end = volume.size_y;
    let mut slab_buf = samplers.take((cols as i32 * DENSITY_SLAB_Y) as usize);
    while slab_end > 0 {
        let slab_start = ((slab_end - 1) / DENSITY_SLAB_Y) * DENSITY_SLAB_Y;
        let slab_h = slab_end - slab_start;
        let slab = Volume {
            min_y: volume.block_y(slab_start),
            size_y: slab_h,
            ..*volume
        };
        let slab_len = slab.len();
        let slice = &mut slab_buf[..slab_len];
        let all_nonpos = if slab.min_y > air_above_y {
            state.sample_density_sign_only(samplers, final_density, slice, &slab)
        } else {
            state.sample_volume(samplers, final_density, slice, &slab);
            false
        };
        let y0 = slab_start as usize;
        let h = slab_h as usize;
        if all_nonpos {
            if max_active_y >= 0 {
                for col in 0..cols {
                    let dst = col * total_y + y0;
                    density[dst..dst + h].fill(-1.0);
                }
            }
        } else {
            if max_active_y < 0 {
                max_active_y = slab_end - 1;
            }
            for col in 0..cols {
                let src = col * h;
                let dst = col * total_y + y0;
                density[dst..dst + h].copy_from_slice(&slice[src..src + h]);
            }
        }
        slab_end = slab_start;
    }
    samplers.give(slab_buf);
    max_active_y
}
