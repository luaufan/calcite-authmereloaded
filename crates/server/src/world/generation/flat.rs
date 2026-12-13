use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};
use calcite_structures::definition::{set_index, structure_set_tag};
use calcite_world::biome_registry;
use calcite_worldgen::FlatTerrain;

use super::worldgen::FlatSetup;
use crate::world::chunk_map::ChunkStatus;
use crate::world::proto::{Heightmap, Proto};

const PLAINS: &str = "minecraft:plains";
const MAX_LAYERS: usize = 4064;

pub fn parse(settings: &Compound) -> Result<FlatSetup, String> {
    let mut layers = Vec::new();
    for layer in settings.list("layers").unwrap_or_default() {
        let Tag::Compound(layer) = layer else {
            return Err("a flat layer is not a compound".to_owned());
        };
        let name = layer.string("block").ok_or("a flat layer has no block")?;
        let block = Block::from_name(&qualified(name)).ok_or_else(|| format!("unknown flat layer block {name}"))?;
        let height = layer.int("height").ok_or("a flat layer has no height")?;
        let height = usize::try_from(height).map_err(|_| format!("flat layer height {height} is negative"))?;
        layers.extend(std::iter::repeat_n(block.default_state(), height));
    }
    if layers.len() > MAX_LAYERS {
        return Err(format!("Sum of layer heights is > {MAX_LAYERS}"));
    }
    let biome = match known_biome(settings) {
        Some(biome) => biome,
        None => biome_id(PLAINS).ok_or("plains is a biome")?,
    };
    let flag = |key: &str| settings.boolean(key).unwrap_or(false);
    let terrain = FlatTerrain::new(layers, biome as u16, flag("lakes"), flag("features"));
    Ok(FlatSetup { terrain, structure_overrides: structure_overrides(settings.get("structure_overrides")) })
}

fn biome_id(name: &str) -> Option<usize> {
    biome_registry().iter().position(|biome| *biome == name)
}

pub fn has_known_biome(settings: &Compound) -> bool {
    known_biome(settings).is_some()
}

fn known_biome(settings: &Compound) -> Option<usize> {
    settings.string("biome").map(qualified).and_then(|name| biome_id(&name))
}

pub fn encoded(settings: &Compound) -> Compound {
    let mut encoded = Compound::new();
    if let Some(overrides) = encoded_overrides(settings.get("structure_overrides")) {
        encoded.insert("structure_overrides".to_owned(), overrides);
    }
    let layers = settings.list("layers").unwrap_or_default().iter().filter_map(|layer| match layer {
        Tag::Compound(layer) => Some(Tag::Compound(encoded_layer(layer))),
        _ => None,
    });
    encoded.insert("layers".to_owned(), Tag::List(layers.collect()));
    let flag = |key: &str| Tag::Byte(i8::from(settings.boolean(key).unwrap_or(false)));
    encoded.insert("lakes".to_owned(), flag("lakes"));
    encoded.insert("features".to_owned(), flag("features"));
    let biome = known_biome(settings).map_or(PLAINS.to_owned(), |id| biome_registry()[id].to_string());
    encoded.insert("biome".to_owned(), Tag::String(biome));
    encoded
}

fn encoded_layer(layer: &Compound) -> Compound {
    let mut encoded = Compound::new();
    if let Some(height) = layer.int("height") {
        encoded.insert("height".to_owned(), Tag::Int(height));
    }
    if let Some(block) = layer.string("block") {
        encoded.insert("block".to_owned(), Tag::String(qualified(block)));
    }
    encoded
}

fn encoded_overrides(tag: Option<&Tag>) -> Option<Tag> {
    structure_overrides(tag)?;
    Some(match tag? {
        Tag::String(name) => match name.strip_prefix('#') {
            Some(tag) => Tag::String(format!("#{}", qualified(tag))),
            None => Tag::String(qualified(name)),
        },
        Tag::List(entries) => {
            let mut names: Vec<Tag> = entries.iter().filter_map(|entry| match entry {
                Tag::String(name) => Some(Tag::String(qualified(name))),
                _ => None,
            }).collect();
            if names.len() == 1 { names.remove(0) } else { Tag::List(names) }
        }
        other => other.clone(),
    })
}

fn structure_overrides(tag: Option<&Tag>) -> Option<Vec<usize>> {
    let names: Vec<&str> = match tag? {
        Tag::String(name) => match name.strip_prefix('#') {
            Some(tag) => return structure_set_tag(&qualified(tag)),
            None => vec![name.as_str()],
        },
        Tag::List(entries) => entries
            .iter()
            .map(|entry| match entry {
                Tag::String(name) => Some(name.as_str()),
                _ => None,
            })
            .collect::<Option<_>>()?,
        _ => return None,
    };
    names.into_iter().map(|name| set_index(&qualified(name))).collect()
}

pub fn build_terrain(terrain: &FlatTerrain, proto: &mut Proto) {
    let min_y = proto.chunk.min_y;
    let height = proto.chunk.sections.len() * 16;
    let layers: Vec<(usize, BlockState)> = terrain.terrain_layers(height).collect();
    for &(index, state) in &layers {
        proto.chunk.fill_layer(min_y + index as i32, state);
    }
    for &kind in Heightmap::after(ChunkStatus::Terrain) {
        let top = layers.iter().rev().find(|(_, state)| kind.is_opaque(*state)).map_or(0, |(index, _)| *index as u64 + 1);
        proto.fill_heightmap(kind, top);
    }
    proto.copy_heightmap(Heightmap::WorldSurface, Heightmap::WorldSurfaceWg);
    proto.copy_heightmap(Heightmap::OceanFloor, Heightmap::OceanFloorWg);
}

fn qualified(name: &str) -> String {
    if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") }
}
