use calcite_lighting::LightLayer;

use super::Source;
use crate::world::chunk_map::ChunkStatus;
use crate::world::light::{LightBlocks, LightEdits, sky_light_sources};
use crate::world::proto::Proto;
use crate::world::shell::{Shell, state};

#[test]
fn a_chunk_lent_to_a_feature_step_keeps_the_sections_its_light_was_initialized_with() {
    let mut level = Shell::new("the_end").level;
    for x in -1..=1 {
        for z in -1..=1 {
            let mut proto = Proto::empty(x, z, level.dimension_type);
            proto.status = ChunkStatus::InitializeLight;
            if (x, z) == (0, 0) {
                proto.chunk.set_block(8, 70, 8, state("minecraft:glowstone"));
            }
            level.protos.insert((x, z), Box::new(proto));
            level.light_generated((x, z), true);
        }
    }
    let Some((Source::Proto(proto), true)) = level.region_source((0, 0)) else {
        panic!("an initialized proto is lent to the feature step");
    };
    level.update_light();
    let sources = sky_light_sources(&proto.chunk);
    let blocks = LightBlocks::from_chunk(&proto.chunk);
    level.protos.insert((0, 0), proto);
    level.light_returned((0, 0), LightEdits::default(), sources, blocks);
    level.light_step((0, 0));
    assert_eq!(level.brightness(LightLayer::Block, [8, 70, 8]), 15);
    assert_eq!(level.brightness(LightLayer::Block, [8, 70, 2]), 9);
}
