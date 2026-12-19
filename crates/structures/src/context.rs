use calcite_random::LegacyRandom;
use calcite_worldgen::biome_manager::BiomeMask;
use calcite_worldgen::debug::DEBUG_SHAPE;
use calcite_worldgen::density_samplers::CornerSamplers;
use calcite_worldgen::flat::FLAT_SHAPE;
use calcite_worldgen::providers::Generation;
use calcite_worldgen::{
    Biome, BiomeSource, FlatTerrain, GeneratorShape, HeightmapKind, LastResult, NoiseColumn, NoiseGenerator, RandomState, SamplerContext,
};

use crate::definition::{BiomeSetDef, HeightDef};
use crate::geometry::Rotation;
use crate::random::set_large_feature_seed;

pub enum Generator<'a> {
    Noise { state: &'a RandomState, noise: &'a NoiseGenerator, biomes: &'a BiomeSource<'a> },
    Flat(&'a FlatTerrain),
    Debug(Biome),
}

pub struct Dimension<'a> {
    pub generator: Generator<'a>,
    pub min_y: i32,
    pub height: i32,
    pub corners: Option<&'a CornerSamplers>,
}

impl<'a> Dimension<'a> {
    pub fn noise(state: &'a RandomState, noise: &'a NoiseGenerator, biomes: &'a BiomeSource<'a>, [min_y, height]: [i32; 2]) -> Dimension<'a> {
        Dimension { generator: Generator::Noise { state, noise, biomes }, min_y, height, corners: None }
    }

    pub fn flat(terrain: &'a FlatTerrain, [min_y, height]: [i32; 2]) -> Dimension<'a> {
        Dimension { generator: Generator::Flat(terrain), min_y, height, corners: None }
    }

    pub fn debug(biome: Biome, [min_y, height]: [i32; 2]) -> Dimension<'a> {
        Dimension { generator: Generator::Debug(biome), min_y, height, corners: None }
    }

    pub fn with_corners(self, corners: &'a CornerSamplers) -> Dimension<'a> {
        Dimension { corners: Some(corners), ..self }
    }

    pub fn fixed_biome(&self) -> Option<Biome> {
        match self.generator {
            Generator::Noise { .. } => None,
            Generator::Flat(terrain) => Some(terrain.biome()),
            Generator::Debug(biome) => Some(biome),
        }
    }

    fn shape(&self) -> GeneratorShape {
        match self.generator {
            Generator::Noise { noise, .. } => noise.shape(),
            Generator::Flat(_) => FLAT_SHAPE,
            Generator::Debug(_) => DEBUG_SHAPE,
        }
    }

    pub fn sea_level(&self) -> i32 {
        self.shape().sea_level
    }

    pub fn generator_min_y(&self) -> i32 {
        self.shape().min_y
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }

    pub fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        match self.generator {
            Generator::Noise { state, noise, .. } => noise.base_height(state, [x, z], [self.min_y, self.height], kind),
            Generator::Flat(terrain) => terrain.base_height(kind, [self.min_y, self.height]),
            Generator::Debug(_) => self.min_y,
        }
    }

    pub fn first_occupied_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        self.base_height(x, z, kind) - 1
    }

    pub fn base_column(&self, x: i32, z: i32) -> NoiseColumn {
        match self.generator {
            Generator::Noise { state, noise, .. } => noise.base_column(state, [x, z], [self.min_y, self.height]),
            Generator::Flat(terrain) => terrain.base_column([self.min_y, self.height]),
            Generator::Debug(_) => NoiseColumn::new(self.min_y, 0),
        }
    }

    pub fn generation(&self) -> Generation {
        self.shape().generation(self.min_y, self.height)
    }

    pub fn sample_height(&self, height: &HeightDef, random: &mut LegacyRandom) -> i32 {
        height.sample(random, &self.generation())
    }

    pub fn origin(&self) -> [i32; 2] {
        match self.generator {
            Generator::Noise { state, .. } if !state.spawn_target().is_empty() => {
                let [x, z] = calcite_worldgen::spawn_finder::find_spawn_position(state);
                [x >> 4, z >> 4]
            }
            _ => [0, 0],
        }
    }

    pub fn possible_biome_mask(&self) -> BiomeMask {
        match self.generator {
            Generator::Noise { biomes, .. } => biomes.possible_biome_mask(),
            Generator::Flat(terrain) => BiomeMask::of([terrain.biome()]),
            Generator::Debug(biome) => BiomeMask::of([biome]),
        }
    }

    pub fn resolve_biome(&self, ctx: &mut SamplerContext, quart: [i32; 3], last: &mut LastResult) -> Biome {
        match self.generator {
            Generator::Noise { state, biomes, .. } => biomes.resolve(state, ctx, quart, last),
            Generator::Flat(terrain) => terrain.biome(),
            Generator::Debug(biome) => biome,
        }
    }

    pub fn visit_biomes_y0(
        &self,
        ctx: &mut SamplerContext,
        min_quart: [i32; 2],
        size: [i32; 2],
        last: &mut LastResult,
        mut visit: impl FnMut(i32, i32, Biome),
    ) {
        match self.generator {
            Generator::Noise { state, biomes, .. } => biomes.resolve_area_y0(state, ctx, min_quart, size, last, visit),
            Generator::Flat(terrain) => {
                let biome = terrain.biome();
                for dz in 0..size[1] {
                    for dx in 0..size[0] {
                        visit(min_quart[0] + dx, min_quart[1] + dz, biome);
                    }
                }
            }
            Generator::Debug(biome) => {
                for dz in 0..size[1] {
                    for dx in 0..size[0] {
                        visit(min_quart[0] + dx, min_quart[1] + dz, biome);
                    }
                }
            }
        }
    }

    fn column_has_biome(&self, ctx: &mut SamplerContext, [x, z]: [i32; 2], [min_quart_y, max_quart_y]: [i32; 2], valid: &BiomeMask, last: &mut LastResult) -> bool {
        let (state, biomes) = match self.generator {
            Generator::Noise { state, biomes, .. } => (state, biomes),
            Generator::Flat(terrain) => return valid.has(terrain.biome()),
            Generator::Debug(biome) => return valid.has(biome),
        };
        let column = biomes.column_resolver(state, ctx, [x, min_quart_y, z], max_quart_y - min_quart_y + 1);
        (min_quart_y..=max_quart_y).any(|y| valid.has(biomes.column_biome(&column, state, ctx, [x, y, z], last)))
    }
}

pub fn biome_mask(biomes: &[Biome]) -> BiomeMask {
    BiomeMask::of(biomes.iter().copied())
}

pub fn set_mask(set: &BiomeSetDef) -> BiomeMask {
    biome_mask(&set.biomes())
}

pub enum Logged {
    Warn(String),
    Error(String),
    Thrown(String),
}

pub struct Context<'a, 'c> {
    pub dimension: &'a Dimension<'a>,
    pub seed: i64,
    pub chunk: [i32; 2],
    pub random: LegacyRandom,
    climate: &'c mut SamplerContext<'static>,
    last: &'c mut LastResult,
    valid_biomes: &'a BiomeMask,
    pub logs: Vec<Logged>,
}

impl<'a, 'c> Context<'a, 'c> {
    pub fn new(
        dimension: &'a Dimension<'a>,
        seed: i64,
        chunk: [i32; 2],
        climate: &'c mut SamplerContext<'static>,
        last: &'c mut LastResult,
        valid_biomes: &'a BiomeMask,
    ) -> Context<'a, 'c> {
        let mut random = LegacyRandom::new(0);
        set_large_feature_seed(&mut random, seed, chunk);
        Context {
            dimension,
            seed,
            chunk,
            random,
            climate,
            last,
            valid_biomes,
            logs: Vec::new(),
        }
    }

    pub fn min_block_x(&self) -> i32 {
        self.chunk[0] << 4
    }

    pub fn min_block_z(&self) -> i32 {
        self.chunk[1] << 4
    }

    pub fn block_x(&self, offset: i32) -> i32 {
        self.min_block_x() + offset
    }

    pub fn block_z(&self, offset: i32) -> i32 {
        self.min_block_z() + offset
    }

    pub fn noise_biome(&mut self, quart: [i32; 3]) -> Biome {
        self.dimension.resolve_biome(self.climate, quart, self.last)
    }

    pub fn is_valid_biome(&mut self, [x, y, z]: [i32; 3]) -> bool {
        let biome = self.noise_biome([x >> 2, y >> 2, z >> 2]);
        self.valid_biomes.has(biome)
    }

    pub fn could_structure_exist_in_column(&mut self, block_x: i32, block_z: i32, min_block_y: i32, max_block_y: i32) -> bool {
        let quarts = [block_x >> 2, block_z >> 2];
        self.dimension.column_has_biome(self.climate, quarts, [min_block_y >> 2, max_block_y >> 2], self.valid_biomes, self.last)
    }

    pub fn could_valid_biome_exist_in_terrain_column(&mut self, block_x: i32, block_z: i32) -> bool {
        let dimension = self.dimension;
        self.could_structure_exist_in_column(block_x, block_z, dimension.min_y - 1, dimension.max_y())
    }

    pub fn could_valid_biome_exist_on_top_of_chunk_center(&mut self) -> bool {
        self.could_valid_biome_exist_in_terrain_column(self.block_x(8), self.block_z(8))
    }

    pub fn biomes_within(&mut self, [x, y, z]: [i32; 3], radius: i32) -> BiomeMask {
        let mut found = BiomeMask::empty();
        for quart_z in (z - radius) >> 2..=(z + radius) >> 2 {
            for quart_x in (x - radius) >> 2..=(x + radius) >> 2 {
                for quart_y in (y - radius) >> 2..=(y + radius) >> 2 {
                    found.insert(self.noise_biome([quart_x, quart_y, quart_z]));
                }
            }
        }
        found
    }

    pub fn on_top_of_chunk_center(&self, kind: HeightmapKind) -> [i32; 3] {
        let [x, z] = [self.block_x(8), self.block_z(8)];
        [x, self.dimension.first_occupied_height(x, z, kind), z]
    }

    fn corner_heights(&self, min_x: i32, size_x: i32, min_z: i32, size_z: i32) -> [i32; 4] {
        let height = |x, z| self.dimension.first_occupied_height(x, z, HeightmapKind::WorldSurfaceWg);
        [
            height(min_x, min_z),
            height(min_x, min_z + size_z),
            height(min_x + size_x, min_z),
            height(min_x + size_x, min_z + size_z),
        ]
    }

    pub fn mean_first_occupied_height(&self, min_x: i32, size_x: i32, min_z: i32, size_z: i32) -> i32 {
        let corners = self.corner_heights(min_x, size_x, min_z, size_z);
        (corners[0] + corners[1] + corners[2] + corners[3]) / 4
    }

    pub fn lowest_y(&self, min_x: i32, min_z: i32, size_x: i32, size_z: i32) -> i32 {
        let corners = self.corner_heights(min_x, size_x, min_z, size_z);
        corners[0].min(corners[1]).min(corners[2].min(corners[3]))
    }

    pub fn lowest_y_in_5by5(&self, x: i32, z: i32, rotation: Rotation) -> [i32; 3] {
        let (offset_x, offset_z) = match rotation {
            Rotation::Clockwise90 => (-5, 5),
            Rotation::Clockwise180 => (-5, -5),
            Rotation::CounterClockwise90 => (5, -5),
            Rotation::None => (5, 5),
        };
        [x, self.lowest_y(x, z, offset_x, offset_z), z]
    }
}
