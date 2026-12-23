pub mod bell;
pub use calcite_world::pos_hash;
pub mod hatching;
pub mod destroy_event;
mod dried_ghast;
pub mod golem_building;
pub mod wither_breaking;
pub mod dragon_blocks;
pub mod level_random;
pub mod sensor_range;
pub mod loot_world;
pub mod follow_ups;
mod campfire;
pub mod candles;
pub mod filefix;
pub mod session_lock;
pub mod saved_reads;
pub mod validation;
pub mod level_recovery;
pub mod upgrader;
mod region_log;
mod biome_fill;
pub mod beacon;
pub mod beds;
pub mod block_entities;
pub mod block_events;
pub mod brewing;
pub mod brushing;
pub mod blocks;
pub mod reshaped;
mod chunk_io;
pub mod chunk_report;
mod chunk_lifecycle;
mod chunk_link;
pub mod chunk_map;
mod chunk_packet;
mod chunk_reads;
pub mod recall;
mod chunk_slots;
pub mod chunk_stamps;
pub mod clip;
pub mod fire;
pub mod containers;
pub mod crafter;
pub mod cooking;
mod fuel;
pub mod loot_thrown;
mod difficulty;
mod dripleaf;
pub mod environment;
pub mod entity_reach;
pub mod eyeblossom;
pub mod dispensing;
pub mod dragon_fight;
pub mod boss_event;
pub mod dragon_bar;
pub mod raids;
pub mod exit_portal;
pub mod end_platform;
mod end_gateway;
mod gateway_exit;
mod end_portal;
pub mod drops;
pub mod predicate_checks;
pub mod slot_reads;
pub(crate) mod explorer_maps;
mod features;
pub mod jigsaw_blocks;
pub mod structure_commands;
mod worldgen_heights;
pub mod fluids;
pub mod game_events;
pub mod frames;
mod generation;
pub mod interaction;
pub mod lectern;
pub mod maps;
mod light;
mod loading_reads;
pub mod loot_unpacks;
pub mod explosion;
pub mod falling;
mod hoppers;
mod jukebox;
mod loader;
mod pistons;
pub mod plates;
mod natural;
mod plants;
mod intersections;
mod poi;
pub use intersections::BlockIntersection;
pub use poi::PoiEvent;
mod portal;
pub mod portal_kind;
mod portal_forcer;
pub mod portal_exit;
pub mod projectile_hits;
mod portal_loading;
mod post_processing;
mod upgrading;
pub mod rectangle;
pub mod rails;
mod proto;
pub mod random_ticks;
pub mod redstone;
pub mod respawn;
mod held_saves;
mod save_pacing;
mod workers;
mod saving;
mod scaffolding;
mod schedule;
mod spawner_eggs;
mod scheduled;
#[cfg(test)]
pub mod shell;
pub mod signs;
mod lightning;
mod minerals;
mod sky;
pub use command_block::{CommandBlockRules, CommandEdit, CommandOutcome, CommandRequest};
pub use sky::LightReader;
pub use hoppers::{CartPull, LooseItems, suck_area};
pub use pistons::{PistonStep, Stuck};
mod tags;
pub mod spawn;
mod speleothem;
pub mod templates;
mod dripping;
mod sponge;
mod structure_check;
mod structure_search;
mod biome_search;
pub use biome_search::BiomeSearch;
mod structures;
pub use structures::{Inside, StructureProbe, structure_listed};
mod ticks;
mod tripwire;
mod frogspawn;
mod shelf;
mod daylight;
mod test_block;
mod command_block;
pub mod potent_sulfur;
pub mod spawner;
pub mod conduit;
pub mod creaking_heart;
pub mod vault;
pub mod trial_spawner;
mod push_up;
pub mod structure_block;
pub mod tnt;
mod weather;
mod weathering;
pub mod creation;
mod initial_spawn;
mod bonus_chest;
pub(crate) mod load_progress;
mod load_report;
mod preparing;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::performance::Performance;

use calcite_data::{BlockState, DimensionType};
use calcite_world::{
    Chunk, Clocks, Dimension, GAME_RULES_FILE, GameRules, LevelData, PoiManager, RANDOM_SEQUENCES_FILE, RandomSequences, STOPWATCHES_FILE,
    SavedDataError, Spawn, Stopwatches, WEATHER_FILE, WORLD_BORDER_FILE, WORLD_CLOCKS_FILE, Weather, WorldBorder, WorldGenSettings,
    dimension_folder,
};

use crate::log::{MAIN_THREAD, SERVER_THREAD};
use saved_reads::load_saved;


use block_entities::{BlockEntities, Tickers};
use block_events::BlockEvents;
use blocks::LevelBlocks;
use chunk_io::{ChunkIo, LevelFiles};
use chunk_report::ChunkReporter;
use loader::Source;
use chunk_reads::ChunkReads;
use chunk_map::{ChunkMap, ChunkRules, Readiness};
use containers::Containers;
use drops::{Drops, SharedSequences};
use fluids::LevelFluids;
use generation::{FLAT, Generator, NOISE, WorldgenEntities, encoded_stem};
pub use generation::{GenerationHooks, OriginalSpawn, SpawnedMobs};
use proto::{Draft, Proto};
use redstone::Redstone;
pub use workers::Relayed;
use workers::Workers;
use saving::ChunkSaving;
pub use saving::ChunkSave;
pub use upgrading::check_upgrade_fixers;
use scheduled::Scheduled;
pub use scheduled::BlockTickPause;
use structures::StructureStore;
use calcite_pathfinding::PathTypeCache;
use calcite_random::{LegacyRandom, RandomSource, unique_seed};
use level_random::LevelRandom;

use crate::wake::Wake;
use weather::LevelWeather;

const OVERWORLD: &str = "minecraft:overworld";
const GENERATED: &str = "generated";
const DEBUG: &str = "minecraft:debug";
const FLAT_SEA_LEVEL: i32 = -63;
const DEBUG_SEA_LEVEL: i32 = 63;
const DIMENSION_TYPES: &str = "minecraft:dimension_type";
const WORLD_CLOCKS: &str = "minecraft:world_clock";

struct Slot {
    chunk: Arc<Chunk>,
    entities: BlockEntities,
    packet: Option<std::sync::Weak<crate::messages::SharedPacket>>,
    unsaved: bool,
    imposter: bool,
    worldgen_heights: worldgen_heights::WorldgenHeights,
    inhabited_time: i64,
}

pub enum ChunkState<'a> {
    Unrequested,
    Loading,
    Loaded(&'a Arc<Chunk>),
    Absent,
}

pub struct Level {
    pub name: String,
    reporter: ChunkReporter,
    pub dimension_type: &'static DimensionType,
    pub type_id: Option<i32>,
    pub sea_level: i32,
    pub border: WorldBorder,
    pub weather: LevelWeather,
    pub random: LevelRandom,
    pub rand_value: i32,
    pub sky_darken: i32,
    pub environment: environment::Environment,
    pub fixed_environment: environment::Environment,
    pub command_blocks: command_block::CommandBlocks,
    pub block_entity_rules: block_entities::BlockEntityRules,
    pub sound_seeds: RefCell<LegacyRandom>,
    pub path_types: RefCell<PathTypeCache>,
    pub poi: RefCell<PoiManager>,
    pub(crate) poi_watch: poi::PoiWatch,
    intersections: intersections::Intersections,
    pub captures_paths: std::cell::Cell<bool>,
    pub(crate) reshaping: reshaped::Reshaping,
    pub rewound: Option<reshaped::Rewound>,
    pub blocks: LevelBlocks,
    pub handling_tick: bool,
    pub(in crate::world) tick_plans: random_ticks::TickPlans,
    pub world_hazard: std::cell::Cell<difficulty::WorldHazard>,
    pub piston_no_clip: std::cell::Cell<Option<calcite_data::Direction>>,
    pub empty_time: i32,
    pub dragon_fight: Option<dragon_fight::DragonFight>,
    pub raids: raids::Raids,
    pub spawn_enemies: bool,
    pub spawning_monsters: bool,
    pub fire: fire::FireRules,
    pub occupants: plates::Occupants,
    pub editors: signs::Editors,
    pub unresolved_signs: Vec<blocks::Pos>,
    pub unresolved_lecterns: Vec<blocks::Pos>,
    pub frames: frames::Frames,
    pub sitting_cats: Vec<crate::physics::Aabb>,
    sequences: SharedSequences,
    pub loot: loot_world::LootWorld,
    pub follow_ups: follow_ups::FollowUps,
    pub maps: maps::SharedMaps,
    pub templates: templates::SharedTemplates,
    pub world_seed: i64,
    drops: Drops,
    pub chunk_map: ChunkMap,
    generator: Generator,
    protos: crate::world::pos_hash::PosMap<(i32, i32), Box<Proto>>,
    drafts: crate::world::pos_hash::PosMap<(i32, i32), Box<Draft>>,
    lent_noise: generation::LentNoise,
    blending: generation::BlendingCache,
    worldgen_entities: WorldgenEntities,
    light: light::LevelLight,
    chunks: chunk_slots::ChunkSlots,
    pub(crate) chunk_reads: ChunkReads,
    loot_unpacks: loot_unpacks::LootUnpacks,
    structures: StructureStore,
    structure_check: structure_check::StructureCheck,
    link: Option<chunk_link::ChunkLink>,
    saving: ChunkSaving,
    scheduled: Scheduled,
    redstone: Redstone,
    block_events: BlockEvents,
    tickers: Tickers,
    game_listeners: game_events::GameListeners,
    posted: Vec<game_events::Posted>,
    stale_vibrations: Vec<blocks::Pos>,
    containers: Containers,
    fluids: LevelFluids,
}

pub struct LoadedEntities {
    pub level: usize,
    pub chunk: (i32, i32),
    pub stored: bool,
    pub entities: Vec<calcite_nbt::Compound>,
}

pub struct World {
    pub dir: PathBuf,
    pub data: LevelData,
    pub rules: GameRules,
    pub weather: Weather,
    pub clocks: Clocks,
    pub random_sequences: SharedSequences,
    pub stopwatches: Stopwatches,
    pub loot: loot_world::LootWorld,
    pub follow_ups: follow_ups::FollowUps,
    pub maps: maps::SharedMaps,
    pub templates: templates::SharedTemplates,
    pub seed: i64,
    pub is_flat: bool,
    pub is_debug: bool,
    pub levels: Vec<Level>,
    pub respawn_data: Spawn,
    pub difficulty: u8,
    workers: Workers,
    io: ChunkIo,
    pub reporter: ChunkReporter,
    loaded_entities: Vec<LoadedEntities>,
    spawn_original: generation::SpawnOriginal,
    spawn_debug: generation::SpawnDebug,
    pub created: bool,
    unsaved_settings: Option<WorldGenSettings>,
    pub bonus_chest: bool,
    saved_tickets: Vec<chunk_map::SavedTickets>,
    pub sensor_range: sensor_range::SensorRange,
    pub loading: Option<crate::embedded::LoadingView>,
}

pub fn saved_data_message(error: SavedDataError) -> String {
    match error {
        SavedDataError::Missing(name) => format!("the world has no data/minecraft/{name}.dat"),
        SavedDataError::Unreadable(name, error) => {
            format!("Failed to parse saved data for '{name}': {error}")
        }
    }
}

fn level_type(dimension: &Dimension) -> Option<&'static DimensionType> {
    match &dimension.dimension_type {
        Some(name) => DimensionType::named(name).map(|(_, dimension_type)| dimension_type),
        None => dimension.stem.compound("type").and_then(DimensionType::inline),
    }
}

#[derive(Clone, Copy)]
pub struct Distances {
    pub view: i32,
    pub simulation: i32,
}

impl World {
    pub fn take_encoded_settings(&mut self) -> Option<WorldGenSettings> {
        let mut settings = self.unsaved_settings.take()?;
        for dimension in &mut settings.dimensions {
            dimension.stem = encoded_stem(dimension);
        }
        Some(settings)
    }

    pub fn load(dir: &Path, start: creation::Start, setup: (usize, Distances, Arc<Performance>), hooks: GenerationHooks, wake: &Wake) -> Result<World, String> {
        ChunkRules::check()?;
        let (loader_threads, distances, performance) = setup;
        let world_data = dir.join("data");
        let saved = saved_data_message;
        let is_created = matches!(start, creation::Start::Created(_));
        let (data, settings) = match start {
            creation::Start::Created(created) => (created.data, created.settings),
            creation::Start::Saved => (
                LevelData::load(dir).map_err(|error| error.to_string())?,
                WorldGenSettings::load(&world_data).map_err(saved)?,
            ),
            creation::Start::Recovered(settings) => (LevelData::load(dir).map_err(|error| error.to_string())?, settings),
        };
        let weather = load_saved(MAIN_THREAD, &world_data, WEATHER_FILE, Weather::load);
        let rules = load_saved(MAIN_THREAD, &world_data, GAME_RULES_FILE, GameRules::load);
        let random_sequences = SharedSequences::new(load_saved(MAIN_THREAD, &world_data, RANDOM_SEQUENCES_FILE, RandomSequences::load));
        let stopwatches = load_saved(MAIN_THREAD, &world_data, STOPWATCHES_FILE, |saved| Stopwatches::load(saved, 0));
        let clock_names = registry_entries(WORLD_CLOCKS).ok_or("world clocks are synchronized")?;
        let clocks = load_saved(MAIN_THREAD, &world_data, WORLD_CLOCKS_FILE, |saved| Clocks::load(saved, clock_names));
        let loot = loot_world::LootWorld { scores: loot_world::ScoreMirror::default(), storage: loot_world::SharedStorage::new(&world_data), clocks: clocks.ticks() };
        let follow_ups = follow_ups::FollowUps::default();
        let baked = creation::baked(&settings.dimensions)?;
        let dimensions: Vec<_> = baked.iter().collect();
        let overworld_generator = dimensions
            .first()
            .filter(|dimension| dimension.name == OVERWORLD)
            .map(|dimension| dimension.generator.as_str())
            .ok_or("the world has no overworld")?;
        let maps = maps::SharedMaps::new(maps::MapStore::new(&world_data));
        let templates = templates::SharedTemplates::new(&dir.join(GENERATED));
        templates.install_for_worldgen();
        let reporter = ChunkReporter::new(dir);
        let mut levels = Vec::new();
        let mut files = Vec::new();
        let mut level_sources = Vec::new();
        let mut saved_tickets = Vec::new();
        for dimension in dimensions {
            let dimension_type = level_type(dimension).ok_or_else(|| format!("{} has an unknown dimension type", dimension.name))?;
            let level_height = [dimension_type.min_y, dimension_type.height];
            let generator = Generator::new(settings.seed, dimension, level_height, settings.generate_structures, &hooks)
                .map_err(|error| format!("{}: {error}", dimension.name))?;
            generator.start_structure_rings().map_err(|error| format!("Failed to start the structure rings thread: {error}"))?;
            let folder = dimension_folder(dir, &dimension.name);
            let level_data = folder.join("data");
            let level_tickets = load_saved(SERVER_THREAD, &level_data, chunk_map::TICKETS_FILE, chunk_map::load_tickets);
            let raids = load_saved(SERVER_THREAD, &level_data, raids::RAIDS_FILE, raids::Raids::load);
            let seed = settings.seed;
            let dragon_fight = dimension_type
                .has_ender_dragon_fight
                .then(|| load_saved(SERVER_THREAD, &level_data, dragon_fight::SAVED_FIGHT, |saved| dragon_fight::DragonFight::load(saved, seed)));
            let border = load_saved(SERVER_THREAD, &level_data, WORLD_BORDER_FILE, WorldBorder::load);
            let sea_level = match dimension.generator.as_str() {
                FLAT => FLAT_SEA_LEVEL,
                DEBUG => DEBUG_SEA_LEVEL,
                NOISE => generation::noise_settings(dimension)
                    .map(|settings| settings.sea_level)
                    .ok_or_else(|| format!("{} uses unknown noise settings", dimension.name))?,
                other => return Err(format!("{} uses unknown generator {other}", dimension.name)),
            };
            level_sources.push((dimension.name.clone(), dimension.generator.clone()));
            files.push(LevelFiles {
                regions: folder.join("region"),
                entities: folder.join("entities"),
                dimension_type,
                reporter: reporter.for_dimension(&dimension.name),
            });
            let mut chunk_map = ChunkMap::new(distances.view, distances.simulation, generator.is_supported());
            if level_tickets.is_none() {
                chunk_map.mark_tickets_dirty();
            }
            saved_tickets.push(level_tickets.unwrap_or_default());
            levels.push(Level::new(LevelSetup {
                name: dimension.name.clone(),
                dimension_type,
                type_id: match &dimension.dimension_type {
                    Some(name) => Some(registry_id(DIMENSION_TYPES, name).ok_or("dimension types are synchronized")?),
                    None => None,
                },
                sea_level,
                border,
                weather: LevelWeather::new(&dimension.name, dimension_type, &weather),
                sequences: random_sequences.clone(),
                loot: loot.clone(),
                follow_ups: follow_ups.clone(),
                maps: maps.clone(),
                templates: templates.clone(),
                world_seed: settings.seed,
                chunk_map,
                generator,
                poi_folder: folder.join("poi"),
                reporter: reporter.for_dimension(&dimension.name),
                dragon_fight,
                raids,
            }));
        }
        let threads = match loader_threads {
            0 => std::thread::available_parallelism()
                .map_or(1, |cores| cores.get().max(1)),
            threads => threads,
        };
        let dimensions = files
            .iter()
            .zip(&level_sources)
            .map(|(files, (dimension, generator))| Source {
                dimension_type: files.dimension_type,
                dimension: dimension.clone(),
                generator: generator.clone(),
                reporter: files.reporter.clone(),
            })
            .collect();
        let workers =
            Workers::start(dimensions, settings.seed, threads, wake, Arc::clone(&performance)).map_err(|error| format!("Failed to start the worker threads: {error}"))?;
        let io = ChunkIo::start(files, workers.sender(), performance).map_err(|error| format!("Failed to start the chunk IO: {error}"))?;
        let data_spawn = data.spawn.clone();
        let mut world = World {
            sensor_range: sensor_range::SensorRange::default(),
            loading: None,
            dir: dir.to_path_buf(),
            data,
            rules,
            weather,
            clocks,
            random_sequences,
            stopwatches,
            loot,
            follow_ups,
            maps,
            templates,
            seed: settings.seed,
            is_flat: overworld_generator == FLAT,
            is_debug: overworld_generator == DEBUG,
            respawn_data: data_spawn.clone(),
            difficulty: 0,
            levels,
            workers,
            io,
            reporter,
            loaded_entities: Vec::new(),
            spawn_original: hooks.spawn_original,
            spawn_debug: hooks.spawn_debug,
            created: is_created,
            bonus_chest: settings.bonus_chest,
            saved_tickets,
            unsaved_settings: Some(settings),
        };
        world.attach_links();
        world.sync_game_time();
        world.update_respawn_data();
        world.update_sky_brightness();
        Ok(world)
    }

    pub fn update_sky_brightness(&mut self) {
        for level in &mut self.levels {
            level.invalidate_attributes(&self.clocks);
            level.note_hazard(self.difficulty, &self.clocks);
            level.update_sky_brightness();
        }
    }

    pub fn level_index(&self, name: &str) -> Option<usize> {
        self.levels.iter().position(|level| level.name == name)
    }

    pub fn chunk(&self, level: usize, x: i32, z: i32) -> ChunkState<'_> {
        let level = &self.levels[level];
        if let Some(Slot { chunk, .. }) = level.chunks.get(&(x, z)) {
            return ChunkState::Loaded(chunk);
        }
        match level.chunk_map.readiness((x, z)) {
            Readiness::Unavailable => ChunkState::Absent,
            _ if level.chunk_map.level((x, z)) > chunk_map::RULES.max_level => ChunkState::Unrequested,
            _ => ChunkState::Loading,
        }
    }

    pub fn block_state(&self, level: usize, [x, y, z]: [i32; 3]) -> BlockState {
        match self.chunk(level, x >> 4, z >> 4) {
            ChunkState::Loaded(chunk) => {
                self.levels[level].touch_chunk((x >> 4, z >> 4));
                chunk.block((x & 15) as usize, y, (z & 15) as usize)
            }
            _ => {
                if self.levels[level].is_inside_build_height(y) {
                    self.levels[level].chunk_reads.miss((x >> 4, z >> 4));
                }
                BlockState::AIR
            }
        }
    }

    pub fn is_loaded(&self, level: usize, [x, y, z]: [i32; 3]) -> bool {
        let dimension = self.levels[level].dimension_type;
        (dimension.min_y..dimension.min_y + dimension.height).contains(&y)
            && matches!(self.chunk(level, x >> 4, z >> 4), ChunkState::Loaded(_))
    }

    pub fn biome(&self, level: usize, position: [i32; 3]) -> Option<u32> {
        self.levels[level].biome_id(position)
    }

    pub fn is_sendable(&self, level: usize, x: i32, z: i32) -> bool {
        self.levels[level].chunk_map.is_ticking((x, z))
    }

    pub fn chunk_packet(&mut self, level: usize, x: i32, z: i32) -> Option<Arc<crate::messages::SharedPacket>> {
        if !self.is_sendable(level, x, z) {
            return None;
        }
        if let Some(Slot {
            packet: Some(packet),
            ..
        }) = self.levels[level].chunks.get(&(x, z))
            && let Some(alive) = packet.upgrade()
        {
            return Some(alive);
        }
        let level_ref = &self.levels[level];
        let Slot { entities, .. } = level_ref.chunks.get(&(x, z))?;
        let encoded = crate::messages::SharedPacket::new(chunk_packet::encode(level_ref, x, z, entities, |dx, dz| {
            match level_ref.chunks.get(&(x + dx, z + dz)) {
                Some(Slot { chunk, .. }) => Some(chunk.as_ref()),
                _ => None,
            }
        }));
        if let Some(crate::world::chunk_slots::Kept { packet, .. }) = self.levels[level].chunks.kept_mut(&(x, z)) {
            *packet = Some(Arc::downgrade(&encoded));
        }
        Some(encoded)
    }
}

pub struct LevelSetup {
    pub name: String,
    pub dimension_type: &'static DimensionType,
    pub type_id: Option<i32>,
    pub sea_level: i32,
    pub border: WorldBorder,
    pub weather: LevelWeather,
    pub sequences: SharedSequences,
    pub loot: loot_world::LootWorld,
    pub follow_ups: follow_ups::FollowUps,
    pub maps: maps::SharedMaps,
    pub templates: templates::SharedTemplates,
    pub world_seed: i64,
    pub chunk_map: ChunkMap,
    pub(in crate::world) generator: Generator,
    pub poi_folder: PathBuf,
    pub reporter: ChunkReporter,
    pub dragon_fight: Option<dragon_fight::DragonFight>,
    pub raids: raids::Raids,
}

impl Level {
    pub fn new(setup: LevelSetup) -> Level {
        let can_have_weather = setup.weather.can_have_weather;
        let mut random = LevelRandom::new(LegacyRandom::new(unique_seed()));
        let dragon_fight = setup.dragon_fight.map(|fight| fight.with_bar(&mut random));
        Level {
            name: setup.name,
            reporter: setup.reporter,
            dimension_type: setup.dimension_type,
            type_id: setup.type_id,
            sea_level: setup.sea_level,
            border: setup.border,
            weather: setup.weather,
            random,
            rand_value: LegacyRandom::new(unique_seed()).next_int(),
            world_hazard: std::cell::Cell::default(),
            sky_darken: 0,
            environment: environment::Environment::new(setup.dimension_type, can_have_weather),
            fixed_environment: environment::Environment::fixed(setup.dimension_type),
            command_blocks: command_block::CommandBlocks::default(),
            block_entity_rules: block_entities::BlockEntityRules::default(),
            sound_seeds: RefCell::new(LegacyRandom::new(unique_seed())),
            blocks: LevelBlocks::new(),
            handling_tick: false,
            tick_plans: random_ticks::TickPlans::default(),
            piston_no_clip: std::cell::Cell::new(None),
            empty_time: 0,
            dragon_fight,
            raids: setup.raids,
            spawn_enemies: true,
            spawning_monsters: true,
            fire: fire::FireRules::default(),
            occupants: plates::Occupants::default(),
            editors: signs::Editors::default(),
            unresolved_signs: Vec::new(),
            unresolved_lecterns: Vec::new(),
            frames: frames::Frames::default(),
            sitting_cats: Vec::new(),
            sequences: setup.sequences,
            loot: setup.loot,
            follow_ups: setup.follow_ups,
            maps: setup.maps,
            templates: setup.templates,
            world_seed: setup.world_seed,
            drops: Drops::default(),
            chunk_map: setup.chunk_map,
            generator: setup.generator,
            protos: Default::default(),
            drafts: Default::default(),
            lent_noise: generation::LentNoise::default(),
            blending: generation::BlendingCache::default(),
            worldgen_entities: WorldgenEntities::default(),
            light: light::LevelLight::new(setup.dimension_type),
            chunks: chunk_slots::ChunkSlots::default(),
            chunk_reads: ChunkReads::default(),
            loot_unpacks: loot_unpacks::LootUnpacks::default(),
            structures: StructureStore::default(),
            structure_check: structure_check::StructureCheck::default(),
            link: None,
            saving: ChunkSaving::default(),
            scheduled: Scheduled::default(),
            redstone: Redstone::default(),
            block_events: BlockEvents::default(),
            tickers: Tickers::default(),
            game_listeners: game_events::GameListeners::default(),
            posted: Vec::new(),
            stale_vibrations: Vec::new(),
            containers: Containers::default(),
            fluids: LevelFluids::default(),
            path_types: RefCell::new(PathTypeCache::default()),
            poi: RefCell::new(PoiManager::new(setup.poi_folder, setup.dimension_type.min_y >> 4, (setup.dimension_type.min_y + setup.dimension_type.height - 1) >> 4)),
            poi_watch: poi::PoiWatch::default(),
            intersections: intersections::Intersections::default(),
            captures_paths: std::cell::Cell::new(false),
            reshaping: reshaped::Reshaping::default(),
            rewound: None,
        }
    }

    pub fn increment_inhabited_time(&mut self, pos: (i32, i32)) {
        self.chunks.inhabit(&pos);
    }

    pub fn inhabited_time(&self, pos: (i32, i32)) -> Option<i64> {
        self.chunks.get(&pos).map(|slot| slot.inhabited_time)
    }

    pub fn chunk_writes(&self) -> u64 {
        self.chunks.writes()
    }

    pub(crate) fn loaded_chunk(&self, x: i32, z: i32) -> Option<&Chunk> {
        match self.chunks.get(&(x, z)) {
            Some(Slot { chunk, .. }) => Some(chunk),
            _ => None,
        }
    }
}

pub fn registry_entries(registry: &str) -> Option<&'static [&'static str]> {
    calcite_data::synchronized_registries()
        .iter()
        .find(|candidate| candidate.name == registry)
        .map(|found| found.entries)
}

pub fn registry_id(registry: &str, entry: &str) -> Option<i32> {
    registry_entries(registry)?
        .iter()
        .position(|candidate| *candidate == entry)
        .map(|id| id as i32)
}
