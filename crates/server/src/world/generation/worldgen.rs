use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use calcite_java::ReportedException;
use calcite_nbt::{Compound, Tag};

use super::CreateEntity;
use calcite_structures::place::{ChunkPlacer, Conditions, Finalize, SpawnedEntity, StartStore, region_random};
use calcite_structures::commands::{PiecesRequest, generate_anywhere, jigsaw_pieces};
use calcite_structures::jigsaw::Unplaced;
use calcite_structures::context::Logged;
use calcite_structures::{Beardifier, Dimension, Piece, References, StructureStart, StructureState, can_create, create_structures_logged};

use super::super::structure_commands::JigsawRequest;
use calcite_worldgen::biome::{Checkerboard, biome_names};
use calcite_worldgen::biome_manager::{obfuscate_seed, remembered_zoomed_quart};
use calcite_worldgen::blending::{Blender, generate_border_ticks};
use calcite_worldgen::context::ContextSampler;
use calcite_worldgen::definition::settings;
use calcite_worldgen::density_samplers::CornerSamplers;
use calcite_worldgen::spawn_finder::find_spawn_position;
use calcite_worldgen::debug::{BARRIER_HEIGHT, DEBUG_SHAPE, STATE_HEIGHT, debug_state};
use calcite_worldgen::flat::FLAT_SHAPE;
use calcite_worldgen::seeding::AnyRandom;
use calcite_worldgen::feature::{Decorator, Region, RegionLight};
use calcite_worldgen::{
    Biome, BiomeSource, CarverBiomes, FlatTerrain, GeneratorShape, LastResult, NoiseGenerator, ParameterList, ProtoChunk, RandomState,
};

const MULTI_NOISE: &str = "minecraft:multi_noise";
const THE_END: &str = "minecraft:the_end";
const FIXED: &str = "minecraft:fixed";
const CHECKERBOARD: &str = "minecraft:checkerboard";
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const CHECKERBOARD_SCALE: i32 = 2;
const CELL_SHIFT: i32 = 2;
const DEFAULT_SPAWN_HEIGHT: i32 = 64;
const DEBUG_FLAGS: u32 = 2;
const WORKER_THREAD: &str = "Worker-Main-1";
const SERVER_THREAD: &str = "Server thread";
const GENERATING_CHUNK: &str = "Exception generating new chunk";

enum Biomes {
    MultiNoise(ParameterList),
    TheEnd,
    Fixed(Biome),
    Checkerboard(Vec<Biome>, u32),
}

pub struct NoiseTerrain {
    state: RandomState,
    generator: NoiseGenerator,
    biomes: Biomes,
}

pub struct FlatSetup {
    pub terrain: FlatTerrain,
    pub structure_overrides: Option<Vec<usize>>,
}

enum Terrain {
    Noise(Box<NoiseTerrain>),
    Flat(FlatSetup),
    Debug(Biome),
}

pub struct Worldgen {
    seed: i64,
    zoom_seed: i64,
    terrain: Terrain,
    decorator: Decorator,
    level_height: [i32; 2],
    structures: Option<OnceLock<StructureState>>,
    corners: CornerSamplers,
    finalize: Finalize,
    create: CreateEntity,
}

pub struct NoiseSetup<'a> {
    pub settings: &'a str,
    pub source: &'a Compound,
}

pub struct WorldgenSetup {
    pub seed: i64,
    pub level_height: [i32; 2],
    pub generate_structures: bool,
    pub finalize: Finalize,
    pub create: CreateEntity,
}

thread_local! {
    static CACHES: RefCell<HashMap<usize, (LastResult, CarverBiomes)>> = RefCell::new(HashMap::new());
}

fn terrain_shape(terrain: &Terrain) -> GeneratorShape {
    match terrain {
        Terrain::Noise(noise) => noise.generator.shape(),
        Terrain::Flat(_) => FLAT_SHAPE,
        Terrain::Debug(_) => DEBUG_SHAPE,
    }
}

impl Worldgen {
    pub fn noise(setup: WorldgenSetup, noise: NoiseSetup) -> Result<Option<Worldgen>, String> {
        let settings_name = noise.settings;
        let settings = settings(settings_name).ok_or_else(|| format!("unknown noise settings {settings_name}"))?;
        let kind = noise.source.string("type").ok_or("the biome source has no type")?;
        let biomes = match kind {
            MULTI_NOISE => Biomes::MultiNoise(super::multi_noise::parameter_list(noise.source)?),
            THE_END => Biomes::TheEnd,
            FIXED => {
                let name = noise.source.string("biome").ok_or("the fixed biome source has no biome")?;
                Biomes::Fixed(biome_id(name)?)
            }
            CHECKERBOARD => checkerboard(noise.source)?,
            _ => return Ok(None),
        };
        let decorator = Decorator::new(&source_of(&biomes));
        let generator = NoiseGenerator::new(settings);
        let [level_min_y, level_height] = setup.level_height;
        let anchors = generator.shape().generation(level_min_y, level_height);
        let terrain = NoiseTerrain { state: RandomState::for_level(setup.seed, settings, anchors), generator, biomes };
        Ok(Some(Worldgen::build(setup, Terrain::Noise(Box::new(terrain)), decorator)))
    }

    pub fn flat(setup: WorldgenSetup, flat: FlatSetup) -> Worldgen {
        let decorator = Decorator::flat(&flat.terrain);
        Worldgen::build(setup, Terrain::Flat(flat), decorator)
    }

    pub fn debug(setup: WorldgenSetup, biome: Biome) -> Worldgen {
        let decorator = Decorator::new(&BiomeSource::Fixed(biome));
        Worldgen::build(setup, Terrain::Debug(biome), decorator)
    }

    pub fn fixed_biome(&self) -> Option<Biome> {
        match &self.terrain {
            Terrain::Debug(biome) => Some(*biome),
            Terrain::Flat(flat) => Some(flat.terrain.biome()),
            Terrain::Noise(_) => None,
        }
    }

    fn build(setup: WorldgenSetup, terrain: Terrain, decorator: Decorator) -> Worldgen {
        let shape = terrain_shape(&terrain);
        let [level_min_y, level_height] = setup.level_height;
        let corners = CornerSamplers::new(setup.seed, shape.legacy_random_source, shape.generation(level_min_y, level_height));
        Worldgen {
            seed: setup.seed,
            zoom_seed: obfuscate_seed(setup.seed),
            terrain,
            decorator,
            level_height: setup.level_height,
            structures: setup.generate_structures.then(OnceLock::new),
            corners,
            finalize: setup.finalize,
            create: setup.create,
        }
    }

    pub fn trim_idle_caches(&self) -> bool {
        self.noise_terrain().is_some_and(|noise| noise.state.trim_if_idle())
    }

    fn noise_terrain(&self) -> Option<&NoiseTerrain> {
        match &self.terrain {
            Terrain::Noise(noise) => Some(noise),
            Terrain::Flat(_) | Terrain::Debug(_) => None,
        }
    }

    pub fn flat_terrain(&self) -> Option<&FlatTerrain> {
        match &self.terrain {
            Terrain::Flat(flat) => Some(&flat.terrain),
            Terrain::Noise(_) | Terrain::Debug(_) => None,
        }
    }

    fn shape(&self) -> GeneratorShape {
        terrain_shape(&self.terrain)
    }

    fn with_caches<T>(&self, level: usize, work: impl FnOnce(&mut LastResult, &mut CarverBiomes) -> T) -> T {
        CACHES.with(|caches| {
            let mut caches = caches.borrow_mut();
            let (last, carvers) = caches.entry(level).or_default();
            work(last, carvers)
        })
    }

    pub fn gen_depth(&self) -> i32 {
        self.shape().height
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn spawn_origin(&self) -> (i32, i32) {
        let Some(noise) = self.noise_terrain() else {
            return (0, 0);
        };
        if noise.state.spawn_target().is_empty() {
            return (0, 0);
        }
        let [x, z] = find_spawn_position(&noise.state);
        (x >> 4, z >> 4)
    }

    pub fn spawn_height(&self) -> i32 {
        match &self.terrain {
            Terrain::Flat(flat) => self.level_height[0] + self.level_height[1].min(flat.terrain.layer_count() as i32),
            Terrain::Noise(_) | Terrain::Debug(_) => DEFAULT_SPAWN_HEIGHT,
        }
    }

    pub fn spawns_original_mobs(&self) -> bool {
        self.noise_terrain().is_some_and(|noise| !noise.generator.settings().disable_mob_generation)
    }

    pub fn region_random(&self, (x, z): (i32, i32)) -> AnyRandom {
        region_random(self.seed, self.shape().legacy_random_source, [x, z])
    }

    pub fn generates_structures(&self) -> bool {
        self.structures.is_some()
    }

    fn with_dimension<T>(&self, work: impl FnOnce(&Dimension) -> T) -> T {
        match &self.terrain {
            Terrain::Noise(noise) => {
                let source = source_of(&noise.biomes);
                work(&Dimension::noise(&noise.state, &noise.generator, &source, self.level_height).with_corners(&self.corners))
            }
            Terrain::Flat(flat) => work(&Dimension::flat(&flat.terrain, self.level_height).with_corners(&self.corners)),
            Terrain::Debug(biome) => work(&Dimension::debug(*biome, self.level_height).with_corners(&self.corners)),
        }
    }

    pub fn structure_state(&self) -> Option<&StructureState> {
        let structures = self.structures.as_ref()?;
        Some(structures.get_or_init(|| {
            self.with_dimension(|dimension| match &self.terrain {
                Terrain::Noise(_) | Terrain::Debug(_) => StructureState::new(dimension, self.seed),
                Terrain::Flat(flat) => StructureState::flat(dimension, self.seed, flat.structure_overrides.as_deref()),
            })
        }))
    }

    pub fn create_structures(&self, level: usize, chunk: [i32; 2], existing: &[usize]) -> Vec<StructureStart> {
        let Some(state) = self.structure_state() else {
            return Vec::new();
        };
        let mut logs = Vec::new();
        let starts = self.with_dimension(|dimension| self.with_caches(level, |last, _| create_structures_logged(dimension, state, chunk, existing, last, &mut logs)));
        let thread = std::thread::current();
        print_logs(thread.name().unwrap_or(WORKER_THREAD), logs);
        starts
    }

    pub fn generate_structure_anywhere(&self, level: usize, structure: usize, chunk: [i32; 2]) -> Result<Option<StructureStart>, String> {
        let mut logs = Vec::new();
        let start = self.with_dimension(|dimension| self.with_caches(level, |last, _| generate_anywhere(dimension, self.seed, structure, chunk, last, &mut logs)));
        if let Some(index) = logs.iter().position(|logged| matches!(logged, Logged::Thrown(_)))
            && let Logged::Thrown(exception) = logs.swap_remove(index)
        {
            return Err(exception);
        }
        print_logs(SERVER_THREAD, logs);
        Ok(start)
    }

    pub fn jigsaw_pieces(&self, level: usize, request: &JigsawRequest) -> Result<Vec<Piece>, Unplaced> {
        let JigsawRequest { pool, target, max_depth, position, .. } = *request;
        let pieces_request = PiecesRequest { pool, target, max_depth, position };
        let mut logs = Vec::new();
        let pieces = self.with_dimension(|dimension| self.with_caches(level, |last, _| jigsaw_pieces(dimension, self.seed, pieces_request, last, &mut logs)));
        print_logs(SERVER_THREAD, logs);
        pieces
    }

    pub fn finalize(&self) -> Finalize {
        self.finalize
    }

    pub fn can_create(&self, level: usize, chunk: [i32; 2], structure: usize) -> bool {
        let mut logs = Vec::new();
        let creatable = self.with_dimension(|dimension| self.with_caches(level, |last, _| can_create(dimension, self.seed, chunk, structure, last, &mut logs)));
        print_logs(SERVER_THREAD, logs);
        creatable
    }

    pub fn possible_biomes(&self) -> Vec<u32> {
        match &self.terrain {
            Terrain::Noise(noise) => source_of(&noise.biomes).possible_biomes().into_iter().map(u32::from).collect(),
            Terrain::Flat(flat) => vec![u32::from(flat.terrain.biome())],
            Terrain::Debug(biome) => vec![u32::from(*biome)],
        }
    }

    pub fn noise_biome(&self, level: usize, quart: [i32; 3]) -> u32 {
        match &self.terrain {
            Terrain::Noise(noise) => {
                let source = source_of(&noise.biomes);
                u32::from(self.with_caches(level, |last, _| source.noise_biome(&noise.state, quart, last)))
            }
            Terrain::Flat(flat) => u32::from(flat.terrain.biome()),
            Terrain::Debug(biome) => u32::from(*biome),
        }
    }

    pub fn zoom_seed(&self) -> i64 {
        self.zoom_seed
    }

    pub fn uncached_biome(&self, level: usize, block: [i32; 3]) -> u32 {
        self.noise_biome(level, remembered_zoomed_quart(block, self.zoom_seed))
    }

    pub fn create_noise_biomes(&self, level: usize, chunk: &mut ProtoChunk, blender: Option<&Blender>) {
        if let Some(noise) = self.noise_terrain() {
            let source = source_of(&noise.biomes);
            self.with_caches(level, |last, _| source.create_noise_biomes(&noise.state, blender, chunk, last));
        }
    }

    pub fn build_terrain(&self, level: usize, (beardifier, blender): (&Beardifier, Option<&Blender>), chunk: &mut ProtoChunk) {
        let Some(noise) = self.noise_terrain() else {
            return;
        };
        let source = source_of(&noise.biomes);
        self.with_caches(level, |last, carvers| {
            let hooks = (Some(beardifier as &dyn ContextSampler), blender);
            noise.generator.build_terrain(&noise.state, (&source, last, carvers), hooks, chunk);
        });
    }

    pub fn decorates_nothing(&self) -> bool {
        self.decorator.is_empty() && !matches!(self.terrain, Terrain::Debug(_))
    }

    pub fn begin_decorating(&self) {
        if let Some(flat) = self.flat_terrain() {
            flat.adjust();
        }
    }

    pub fn decorate(
        &self,
        level: usize,
        chunks: &mut [ProtoChunk],
        (references, light): (References, &dyn RegionLight),
        starts: &mut dyn StartStore,
        conditions: Conditions,
    ) -> Vec<SpawnedEntity> {
        let center = [chunks[4].x(), chunks[4].z()];
        let shape = self.shape();
        if let Terrain::Debug(_) = self.terrain {
            let mut region = Region::new(self.seed, shape, chunks);
            place_debug_blocks(&mut region, center);
            drop(region);
            chunks[4].set_status(calcite_worldgen::ChunkStatus::Features);
            return Vec::new();
        }
        let mut placer = ChunkPlacer::new(self.seed, references, starts, self.finalize.under(conditions));
        let uncached_biome = |block: [i32; 3]| self.uncached_biome(level, block) as Biome;
        let mut region = Region::new(self.seed, shape, chunks).with_light(light).with_uncached_biome(&uncached_biome);
        self.decorator.decorate_with_structures(&mut region, &mut |step, region, random, seed| {
            placer.place_step(step, region, random, seed);
        });
        let thread = std::thread::current();
        for error in region.take_errors() {
            crate::log::error_from(thread.name().unwrap_or(WORKER_THREAD), &error);
        }
        for warning in region.take_warnings() {
            crate::log::warn_from(thread.name().unwrap_or(WORKER_THREAD), &warning);
        }
        drop(region);
        let old: [bool; 9] = std::array::from_fn(|index| chunks[index].is_old_noise_generation());
        generate_border_ticks(&mut chunks[4], |[dx, dz]| old[((dz + 1) * 3 + dx + 1) as usize]);
        chunks[4].set_status(calcite_worldgen::ChunkStatus::Features);
        let mut entities = placer.entities;
        entities.iter_mut().for_each(self.create);
        entities
    }
}

fn source_of(biomes: &Biomes) -> BiomeSource<'_> {
    match biomes {
        Biomes::MultiNoise(list) => BiomeSource::MultiNoise(list),
        Biomes::TheEnd => BiomeSource::the_end(),
        Biomes::Fixed(biome) => BiomeSource::Fixed(*biome),
        Biomes::Checkerboard(biomes, shift) => BiomeSource::Checkerboard(Checkerboard { biomes, shift: *shift }),
    }
}

fn biome_id(name: &str) -> Result<Biome, String> {
    biome_names().iter().position(|biome| *biome == name).map(|id| id as Biome).ok_or_else(|| format!("unknown biome {name}"))
}

fn checkerboard(source: &Compound) -> Result<Biomes, String> {
    let biomes = match source.get("biomes") {
        Some(Tag::String(tag)) if tag.starts_with('#') => {
            calcite_data::tags().get(BIOME_REGISTRY, &tag[1..]).unwrap_or(&[]).iter().map(|&id| id as Biome).collect()
        }
        Some(Tag::String(name)) => vec![biome_id(name)?],
        Some(Tag::List(names)) => names
            .iter()
            .map(|name| match name {
                Tag::String(name) => biome_id(name),
                _ => Err("a checkerboard biome is not an id".to_owned()),
            })
            .collect::<Result<_, _>>()?,
        _ => return Err("the checkerboard biome source has no biomes".to_owned()),
    };
    let scale = source.get("scale").and_then(Tag::int_value).unwrap_or(CHECKERBOARD_SCALE);
    Ok(Biomes::Checkerboard(biomes, (scale + CELL_SHIFT) as u32))
}

fn place_debug_blocks(region: &mut Region, [chunk_x, chunk_z]: [i32; 2]) {
    let barrier = calcite_data::Block::from_name("minecraft:barrier").map_or(calcite_data::BlockState::AIR, calcite_data::Block::default_state);
    for x in 0..16 {
        for z in 0..16 {
            let (world_x, world_z) = ((chunk_x << 4) + x, (chunk_z << 4) + z);
            region.set_block([world_x, BARRIER_HEIGHT, world_z], barrier, DEBUG_FLAGS);
            region.set_block([world_x, STATE_HEIGHT, world_z], debug_state(world_x, world_z), DEBUG_FLAGS);
        }
    }
}

fn print_logs(thread: &str, logs: Vec<Logged>) {
    for logged in logs {
        match logged {
            Logged::Warn(message) => crate::log::warn_from(thread, &message),
            Logged::Error(message) => crate::log::error_from(thread, &message),
            Logged::Thrown(exception) => ReportedException::throw(GENERATING_CHUNK, exception),
        }
    }
}
