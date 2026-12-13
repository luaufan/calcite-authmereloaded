use calcite_data::DimensionType;
use calcite_java::{block_pos_hash, collection_set_capacity, hash_map_order, hash_map_order_in};
use calcite_nbt::{Compound, Tag};
use calcite_world::{STATUS, SavedParts, serialize};

use super::Proto;

pub fn serialize_proto(proto: &Proto, structures: Compound, dimension: &DimensionType, game_time: i64) -> Compound {
    let ticks = |kept: &Option<Tag>| match kept {
        Some(Tag::List(ticks)) => ticks
            .iter()
            .filter_map(|tick| match tick {
                Tag::Compound(tick) => Some(tick.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let [block_ticks, fluid_ticks, post_processing] = match proto.generated.as_deref() {
        Some(generated) => super::draft::saved_tags(generated).map(Some),
        None => [proto.chunk.kept.block_ticks.clone(), proto.chunk.kept.fluid_ticks.clone(), proto.post_processing.clone()],
    };
    let parts = SavedParts {
        block_entities: pending_save_order(&proto.chunk.block_entities),
        block_ticks: ticks(&block_ticks),
        fluid_ticks: ticks(&fluid_ticks),
        structures,
        worldgen_heightmaps: Default::default(),
        noise_biomes: proto.noise_biomes().map(<[_]>::to_vec),
    };
    let mut tag = serialize(&proto.chunk, dimension, parts, game_time);
    tag.insert(STATUS.to_owned(), Tag::String(proto.status.name().to_owned()));
    let mut heightmaps = Compound::new();
    for (kind, longs) in proto.present_heightmaps() {
        heightmaps.insert(kind.key().to_owned(), Tag::LongArray(longs.iter().map(|&long| long as i64).collect()));
    }
    tag.insert("Heightmaps".to_owned(), Tag::Compound(heightmaps));
    if let Some(retrogen) = &proto.retrogen {
        retrogen.write(&mut tag);
    }
    let entities = proto.entities().iter().cloned().map(Tag::Compound).collect();
    tag.insert("entities".to_owned(), Tag::List(entities));
    if let Some(post_processing) = post_processing {
        tag.insert("PostProcessing".to_owned(), post_processing);
    }
    tag.into_java_order()
}

fn pending_save_order(entities: &[Compound]) -> Vec<Compound> {
    let hashes: Vec<i32> = entities
        .iter()
        .map(|entity| block_pos_hash(["x", "y", "z"].map(|axis| entity.int(axis).unwrap_or(0))))
        .collect();
    let pending = hash_map_order(&hashes);
    let inserted: Vec<i32> = pending.iter().map(|&index| hashes[index]).collect();
    hash_map_order_in(&inserted, collection_set_capacity(entities.len()))
        .into_iter()
        .map(|slot| entities[pending[slot]].clone())
        .collect()
}
