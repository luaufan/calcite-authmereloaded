use std::sync::Arc;

use calcite_lighting::{ColumnLight, DataLayer, LAYER_BYTES, LightLayer};

use crate::world::{Level, Slot};

impl Level {
    pub(super) fn sync_column_from(&mut self, pos: (i32, i32), column: &ColumnLight, light_correct: bool) -> bool {
        let chunk = match (self.chunks.get_mut(&pos), self.protos.get_mut(&pos)) {
            (Some(Slot::Loaded { chunk, packet, .. }), _) => {
                *packet = None;
                Arc::make_mut(chunk)
            }
            (None, Some(proto)) => &mut proto.chunk,
            (None, None) => return false,
        };
        let min_section = self.light.min_light_section;
        let count = self.light.light_section_count;
        chunk.kept.light_correct = light_correct;
        for index in 0..count {
            let section_y = min_section + index as i32;
            if let Some(slot) = chunk.block_light.get_mut(index) {
                store(slot, column.data_layer(LightLayer::Block, section_y));
            }
            if let Some(slot) = chunk.sky_light.get_mut(index) {
                store(slot, column.data_layer(LightLayer::Sky, section_y));
            }
        }
        true
    }
}

fn store(slot: &mut Option<Arc<[u8; LAYER_BYTES]>>, layer: Option<&DataLayer>) {
    *slot = layer.filter(|layer| !layer.is_empty()).map(DataLayer::shared);
}

#[test]
fn transient_emitter_leaves_no_saved_block_light() {
    use crate::world::blocks::UPDATE_ALL;
    use crate::world::shell::{Shell, state};

    let mut shell = Shell::new("overworld");
    shell.raw_set([11, -60, 6], state("minecraft:stone"));
    shell.start();
    let level = &mut shell.level;
    let pos = [11, -59, 6];
    let lamp = state("minecraft:jack_o_lantern");
    level.set_block(pos, lamp, UPDATE_ALL);
    level.set_block(pos, state("minecraft:air"), UPDATE_ALL);
    level.update_light();
    for (chunk_pos, section_y) in [((0, 0), -3), ((0, 1), -4)] {
        let Some(Slot::Loaded { chunk, .. }) = level.chunks.get(&chunk_pos) else {
            panic!("expected a loaded test chunk");
        };
        let index = (section_y - level.light.min_light_section) as usize;
        assert!(chunk.block_light[index].is_none());
    }

    level.set_block(pos, lamp, UPDATE_ALL);
    level.update_light();
    assert_eq!(level.brightness(LightLayer::Block, [11, -48, 6]), 4);
    assert_eq!(level.brightness(LightLayer::Block, [11, -59, 16]), 5);
}
