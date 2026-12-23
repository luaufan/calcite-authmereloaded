use calcite_data::DimensionType;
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
        block_entities: super::block_entity_order::save_order(&proto.chunk.block_entities, &proto.created_block_entities),
        block_ticks: ticks(&block_ticks),
        fluid_ticks: ticks(&fluid_ticks),
        structures,
        worldgen_heightmaps: Default::default(),
        noise_biomes: proto.noise_biomes().map(<[_]>::to_vec),
        inhabited_time: proto.chunk.kept.inhabited_time,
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
