use std::sync::Arc;

use calcite_nbt::Tag;

use super::blocks::{UPDATE_INVISIBLE, UPDATE_KNOWN_SHAPE, UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS};
use super::{Level, Slot};

const POST_PROCESS_FLAGS: u32 = UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS | UPDATE_KNOWN_SHAPE | UPDATE_INVISIBLE;

impl Level {
    pub fn post_process_generation(&mut self, pos: (i32, i32), game_time: i64) {
        self.post_process_marks(pos);
        self.upgrade_chunk(pos);
        self.start_ticking_chunk(pos, game_time);
    }

    fn post_process_marks(&mut self, (x, z): (i32, i32)) {
        let Some(Slot { chunk, .. }) = self.chunks.get_mut(&(x, z)) else {
            return;
        };
        if chunk.kept.post_processing.is_none() {
            return;
        }
        let Some(Tag::List(sections)) = Arc::make_mut(chunk).kept.post_processing.take() else {
            return;
        };
        let min_y = self.min_y();
        for (index, offsets) in sections.iter().enumerate() {
            let Tag::List(offsets) = offsets else {
                continue;
            };
            let section_y = min_y + index as i32 * 16;
            for offset in offsets.iter().filter_map(Tag::int_value) {
                let pos = [(x << 4) + (offset & 15), section_y + (offset >> 4 & 15), (z << 4) + (offset >> 8 & 15)];
                self.post_process(pos);
            }
        }
    }

    fn post_process(&mut self, pos: [i32; 3]) {
        let state = self.block(pos);
        let fluid = state.fluid_state();
        if !fluid.is_empty() {
            self.tick_fluid(pos, fluid.kind());
        }
        if state.is_liquid_block() {
            self.liquid_tick(state, pos);
            return;
        }
        let updated = self.update_from_neighbour_shapes_ticking(state, pos);
        if updated != state {
            self.set_block(pos, updated, POST_PROCESS_FLAGS);
        }
    }
}
