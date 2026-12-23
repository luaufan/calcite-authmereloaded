use calcite_data::{BlockState, DimensionType};
use calcite_nbt::{Compound, Tag};

use crate::chunk::{Chunk, HeightmapKind, NOISE_BIOMES, STATUS, WORLDGEN_HEIGHTMAP_KEYS, biome_registry};
use crate::container::{Container, Kind};
use crate::level_data::DATA_VERSION;

const FULL: &str = "minecraft:full";

pub struct SavedParts {
    pub block_entities: Vec<Compound>,
    pub block_ticks: Vec<Compound>,
    pub fluid_ticks: Vec<Compound>,
    pub structures: Compound,
    pub worldgen_heightmaps: [Option<Vec<u64>>; 2],
    pub noise_biomes: Option<Vec<Container>>,
    pub inhabited_time: i64,
}

pub fn serialize(chunk: &Chunk, dimension: &DimensionType, parts: SavedParts, game_time: i64) -> Compound {
    let mut tag = Compound::new();
    tag.insert("DataVersion".to_owned(), Tag::Int(DATA_VERSION));
    tag.insert("xPos".to_owned(), Tag::Int(chunk.x));
    tag.insert("yPos".to_owned(), Tag::Int(dimension.min_section()));
    tag.insert("zPos".to_owned(), Tag::Int(chunk.z));
    tag.insert("LastUpdate".to_owned(), Tag::Long(game_time));
    tag.insert("InhabitedTime".to_owned(), Tag::Long(parts.inhabited_time));
    tag.insert(STATUS.to_owned(), Tag::String(FULL.to_owned()));
    if let Some(blending) = &chunk.kept.blending_data {
        tag.insert("blending_data".to_owned(), blending.clone());
    }
    tag.insert("sections".to_owned(), Tag::List(sections(chunk, dimension, parts.noise_biomes.as_deref())));
    if chunk.kept.light_correct {
        tag.insert("isLightOn".to_owned(), Tag::Byte(1));
    }
    let list = |tags: Vec<Compound>| Tag::List(tags.into_iter().map(Tag::Compound).collect());
    tag.insert("block_entities".to_owned(), list(parts.block_entities));
    tag.insert("block_ticks".to_owned(), list(parts.block_ticks));
    tag.insert("fluid_ticks".to_owned(), list(parts.fluid_ticks));
    let post_processing = match &chunk.kept.post_processing {
        Some(kept) => kept.clone(),
        None => Tag::List(chunk.sections.iter().map(|_| Tag::List(Vec::new())).collect()),
    };
    tag.insert("PostProcessing".to_owned(), post_processing);
    if let Some(upgrade) = chunk.kept.upgrade_data.as_ref().filter(|upgrade| !upgrade.is_empty()) {
        tag.insert("UpgradeData".to_owned(), Tag::Compound(upgrade.write()));
    }
    let mut heightmaps = Compound::new();
    for kind in HeightmapKind::ALL {
        let longs = chunk.heightmap(kind).iter().map(|&long| long as i64).collect();
        heightmaps.insert(kind.key().to_owned(), Tag::LongArray(longs));
    }
    for (key, longs) in WORLDGEN_HEIGHTMAP_KEYS.iter().zip(&parts.worldgen_heightmaps) {
        if let Some(longs) = longs {
            heightmaps.insert((*key).to_owned(), Tag::LongArray(longs.iter().map(|&long| long as i64).collect()));
        }
    }
    tag.insert("Heightmaps".to_owned(), Tag::Compound(heightmaps));
    tag.insert("structures".to_owned(), Tag::Compound(parts.structures));
    tag.into_java_order()
}

fn sections(chunk: &Chunk, dimension: &DimensionType, noise_biomes: Option<&[Container]>) -> Vec<Tag> {
    let mut sections = Vec::new();
    for light_index in 0..chunk.sections.len() + 2 {
        let mut section = Compound::new();
        if let Some(blocks) = light_index.checked_sub(1).and_then(|index| chunk.sections.get(index)) {
            section.insert("block_states".to_owned(), Tag::Compound(block_states(&blocks.blocks)));
            section.insert("biomes".to_owned(), Tag::Compound(biomes(&blocks.biomes, Kind::Biomes)));
            if let Some(noise) = noise_biomes.and_then(|noise| noise.get(light_index - 1)) {
                section.insert(NOISE_BIOMES.to_owned(), Tag::Compound(biomes(noise, Kind::NoiseBiomes)));
            }
        }
        if let Some(Some(light)) = chunk.block_light.get(light_index) {
            section.insert("BlockLight".to_owned(), light_array(&light.to_bytes()));
        }
        if dimension.has_skylight
            && let Some(Some(light)) = chunk.sky_light.get(light_index)
        {
            section.insert("SkyLight".to_owned(), light_array(&light.to_bytes()));
        }
        if !section.is_empty() {
            let y = dimension.min_section() - 1 + light_index as i32;
            section.insert("Y".to_owned(), Tag::Byte(y as i8));
            sections.push(Tag::Compound(section));
        }
    }
    sections
}

fn light_array(light: &[u8]) -> Tag {
    Tag::ByteArray(light.iter().map(|&byte| byte as i8).collect())
}

fn block_states(container: &Container) -> Compound {
    packed(container, Kind::Blocks, |id| {
        let state = u16::try_from(id)
            .ok()
            .and_then(BlockState::from_id)
            .unwrap_or(BlockState::AIR);
        block_state(state)
    })
}

fn biomes(container: &Container, kind: Kind) -> Compound {
    let names = biome_registry();
    packed(container, kind, |id| {
        Tag::String(names.get(id as usize).copied().unwrap_or_default().to_owned())
    })
}

fn packed(container: &Container, kind: Kind, entry: impl Fn(u32) -> Tag) -> Compound {
    let (palette, data) = container.pack(kind);
    let mut tag = Compound::new();
    tag.insert("palette".to_owned(), Tag::List(palette.into_iter().map(entry).collect()));
    if let Some(data) = data {
        tag.insert("data".to_owned(), Tag::LongArray(data));
    }
    tag
}

pub fn block_state(state: BlockState) -> Tag {
    let block = state.block();
    if state == block.default_state() {
        return Tag::String(block.name().to_owned());
    }
    let mut properties = Compound::new();
    for property in block.properties().collect::<Vec<_>>().into_iter().rev() {
        let value = state.value(property).expect("a block's states have all its properties");
        properties.insert(property.name().to_owned(), Tag::String(property.values()[value].to_owned()));
    }
    let mut tag = Compound::new();
    tag.insert("id".to_owned(), Tag::String(block.name().to_owned()));
    tag.insert("properties".to_owned(), Tag::Compound(properties));
    Tag::Compound(tag)
}
