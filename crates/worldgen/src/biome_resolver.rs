use crate::biome::{Biome, BiomeSource};
use crate::biome_manager::BiomeMask;
use crate::climate::{LastResult, target};
use crate::context::SamplerContext;
use crate::random_state::RandomState;
use crate::volume::Volume;

const QUART_SIZE: i32 = 4;

pub struct ColumnResolver {
    min_quart_y: i32,
    climate: Option<[Vec<f32>; 6]>,
}

impl BiomeSource<'_> {
    pub fn possible_biome_mask(&self) -> BiomeMask {
        BiomeMask::of(self.possible_biomes())
    }

    pub fn resolve(&self, state: &RandomState, ctx: &mut SamplerContext, [x, y, z]: [i32; 3], last: &mut LastResult) -> Biome {
        match self {
            BiomeSource::MultiNoise(parameters) => {
                let climate = state
                    .climate()
                    .map(|function| state.sample(ctx, function, x << 2, y << 2, z << 2));
                parameters.find(&target(climate), last)
            }
            BiomeSource::TheEnd(biomes) => biomes.at(state, ctx, [x, y, z]),
            BiomeSource::Fixed(biome) => *biome,
            BiomeSource::Checkerboard(checkerboard) => checkerboard.at([x, y, z]),
        }
    }

    pub fn resolve_area_y0(
        &self,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [min_quart_x, min_quart_z]: [i32; 2],
        [size_x, size_z]: [i32; 2],
        last: &mut LastResult,
        mut visit: impl FnMut(i32, i32, Biome),
    ) {
        match self {
            BiomeSource::MultiNoise(parameters) => {
                let volume = Volume::stepped(
                    [size_x, 1, size_z],
                    [min_quart_x << 2, 0, min_quart_z << 2],
                    [QUART_SIZE; 3],
                );
                let len = volume.len();
                let climate = state.climate().map(|function| {
                    let mut buffer = ctx.take(len);
                    state.sample_volume(ctx, function, &mut buffer, &volume);
                    buffer
                });
                for dz in 0..size_z {
                    for dx in 0..size_x {
                        let index = volume.index(dx, 0, dz);
                        let biome = parameters.find(&target(climate.each_ref().map(|values| values[index])), last);
                        visit(min_quart_x + dx, min_quart_z + dz, biome);
                    }
                }
                for buffer in climate {
                    ctx.give(buffer);
                }
            }
            _ => {
                for dz in 0..size_z {
                    for dx in 0..size_x {
                        let qx = min_quart_x + dx;
                        let qz = min_quart_z + dz;
                        visit(qx, qz, self.resolve(state, ctx, [qx, 0, qz], last));
                    }
                }
            }
        }
    }

    pub fn column_resolver(
        &self,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [quart_x, min_quart_y, quart_z]: [i32; 3],
        quart_height: i32,
    ) -> ColumnResolver {
        let climate = match self {
            BiomeSource::MultiNoise(_) => {
                let volume = Volume::stepped(
                    [1, quart_height, 1],
                    [quart_x << 2, min_quart_y << 2, quart_z << 2],
                    [QUART_SIZE; 3],
                );
                Some(state.climate().map(|function| {
                    let mut buffer = vec![0.0; volume.len()];
                    state.sample_volume(ctx, function, &mut buffer, &volume);
                    buffer
                }))
            }
            BiomeSource::TheEnd(_) | BiomeSource::Fixed(_) | BiomeSource::Checkerboard(_) => None,
        };
        ColumnResolver { min_quart_y, climate }
    }

    pub fn column_biome(
        &self,
        column: &ColumnResolver,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [x, y, z]: [i32; 3],
        last: &mut LastResult,
    ) -> Biome {
        match (self, &column.climate) {
            (BiomeSource::MultiNoise(parameters), Some(climate)) => {
                let index = (y - column.min_quart_y) as usize;
                parameters.find(&target(climate.each_ref().map(|values| values[index])), last)
            }
            _ => self.resolve(state, ctx, [x, y, z], last),
        }
    }
}
