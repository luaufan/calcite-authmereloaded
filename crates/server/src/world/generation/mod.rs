mod blending;
mod flat;
mod multi_noise;
mod noise_source;
mod run;
mod spawn;
mod worldgen;

use std::sync::Arc;

use calcite_nbt::{Compound, Tag};

use calcite_structures::place::{Finalize, FinalizeEntity, SpawnedEntity};
use calcite_world::Dimension;
use calcite_worldgen::definition::SettingsDef;

pub use blending::BlendingCache;
pub use noise_source::LentNoise;
pub use run::Ran;
pub use spawn::{OriginalMobs, OriginalSpawn, SpawnDebug, SpawnOriginal, SpawnedMobs};
pub use worldgen::Worldgen;
use worldgen::{NoiseSetup, WorldgenSetup};

pub fn noise_settings(dimension: &Dimension) -> Option<&'static SettingsDef> {
    match &dimension.noise_settings {
        Some(name) => calcite_worldgen::definition::settings(name),
        None => dimension.generator_settings.as_ref().and_then(calcite_worldgen::definition::inline_settings),
    }
}

#[derive(Default)]
pub struct WorldgenEntities {
    pub chunks: Vec<((i32, i32), Vec<Compound>)>,
    pub created: usize,
}

pub type CreateEntity = fn(&mut SpawnedEntity);

#[derive(Clone, Copy)]
pub struct GenerationHooks {
    pub finalize: FinalizeEntity,
    pub create: CreateEntity,
    pub spawn_original: SpawnOriginal,
    pub spawn_debug: SpawnDebug,
}

pub const FLAT: &str = "minecraft:flat";
pub const NOISE: &str = "minecraft:noise";
pub const DEBUG: &str = "minecraft:debug";
const DEBUG_BIOME: &str = "minecraft:plains";
const STRUCTURE_RINGS_THREAD: &str = "structureRings";

pub fn lacks_flat_biome(dimension: &Dimension) -> bool {
    dimension.generator == FLAT
        && dimension.stem.compound("generator").and_then(|generator| generator.compound("settings")).is_some_and(|settings| !flat::has_known_biome(settings))
}

pub fn encoded_stem(dimension: &Dimension) -> Compound {
    let Some(generator) = dimension.stem.compound("generator") else {
        return dimension.stem.clone();
    };
    let mut encoded = Compound::new();
    encoded.insert("type".to_owned(), Tag::String(dimension.generator.clone()));
    match dimension.generator.as_str() {
        FLAT => {
            let settings = generator.compound("settings").map(flat::encoded).unwrap_or_default();
            encoded.insert("settings".to_owned(), Tag::Compound(settings));
        }
        NOISE => {
            for key in ["biome_source", "settings"] {
                if let Some(value) = generator.get(key) {
                    encoded.insert(key.to_owned(), value.clone());
                }
            }
        }
        DEBUG => {}
        _ => return dimension.stem.clone(),
    }
    let mut stem = Compound::new();
    if let Some(kind) = dimension.stem.get("type") {
        stem.insert("type".to_owned(), kind.clone());
    }
    stem.insert("generator".to_owned(), Tag::Compound(encoded));
    stem
}

pub enum Generator {
    Flat(Arc<Worldgen>),
    Noise(Arc<Worldgen>),
    Debug(Arc<Worldgen>),
    Unsupported,
}

impl Generator {
    pub fn new(seed: i64, dimension: &Dimension, level_height: [i32; 2], generate_structures: bool, hooks: &GenerationHooks) -> Result<Generator, String> {
        let setup = WorldgenSetup { seed, level_height, generate_structures, finalize: Finalize::new(hooks.finalize), create: hooks.create };
        match dimension.generator.as_str() {
            FLAT => {
                let settings = dimension.generator_settings.as_ref().ok_or("a flat generator has no settings")?;
                Ok(Generator::Flat(Arc::new(Worldgen::flat(setup, flat::parse(settings)?))))
            }
            NOISE => {
                let (Some(settings), Some(source)) = (noise_settings(dimension), &dimension.biome_source) else {
                    return Ok(Generator::Unsupported);
                };
                let noise = NoiseSetup { settings: settings.name, source };
                Ok(Worldgen::noise(setup, noise)?.map_or(Generator::Unsupported, |worldgen| Generator::Noise(Arc::new(worldgen))))
            }
            DEBUG => Ok(Generator::Debug(Arc::new(Worldgen::debug(setup, calcite_worldgen::biome::biome(DEBUG_BIOME))))),
            _ => Ok(Generator::Unsupported),
        }
    }

    pub fn start_structure_rings(&self) -> std::io::Result<()> {
        let Some(worldgen) = self.worldgen().filter(|worldgen| worldgen.generates_structures()).cloned() else {
            return Ok(());
        };
        std::thread::Builder::new().name(STRUCTURE_RINGS_THREAD.to_owned()).spawn(move || {
            worldgen.structure_state();
        })?;
        Ok(())
    }

    pub fn is_supported(&self) -> bool {
        !matches!(self, Generator::Unsupported)
    }

    pub fn data_fix_name(&self) -> Option<&'static str> {
        match self {
            Generator::Flat(_) => Some(FLAT),
            Generator::Noise(_) => Some(NOISE),
            Generator::Debug(_) => Some(DEBUG),
            Generator::Unsupported => None,
        }
    }

    pub fn worldgen(&self) -> Option<&Arc<Worldgen>> {
        match self {
            Generator::Flat(worldgen) | Generator::Noise(worldgen) | Generator::Debug(worldgen) => Some(worldgen),
            Generator::Unsupported => None,
        }
    }
}
