use calcite_data::BlockState;
use calcite_lighting::{ChunkSkyLightSources, LevelLightEngine, LightChunkGetter, LightLayer, has_different_light_properties};
use calcite_world::{Chunk, Section};

use super::view::LightBlocks;
use super::worker::LightCmd;
use crate::world::Level;
use crate::world::blocks::Pos;

#[derive(Default)]
pub struct LightEdits {
    pub(super) sections: Vec<(Pos, bool)>,
    pub(super) blocks: Vec<Pos>,
}

pub struct LightChange {
    pub edits: LightEdits,
    pub sources: Box<ChunkSkyLightSources>,
    pub blocks: LightBlocks,
}

pub fn light_edits(before: &[(usize, Section)], after: &Chunk) -> LightEdits {
    let mut edits = LightEdits::default();
    let min_section = after.min_y >> 4;
    for (index, old) in before {
        let (index, new) = (*index, &after.sections[*index]);
        let (was_empty, empty) = (old.has_only_air(), new.has_only_air());
        if was_empty && empty {
            continue;
        }
        let section_y = min_section + index as i32;
        if was_empty != empty {
            edits.sections.push(([after.x, section_y, after.z], empty));
        }
        let (mut old_ids, mut new_ids) = ([0; 4096], [0; 4096]);
        old.blocks.unpack_into(&mut old_ids);
        new.blocks.unpack_into(&mut new_ids);
        for (slot, (&old_id, &new_id)) in old_ids.iter().zip(&new_ids).enumerate() {
            if old_id != new_id && has_different_light_properties(state(old_id), state(new_id)) {
                let (x, y, z) = ((slot & 15) as i32, (slot >> 8) as i32, (slot >> 4 & 15) as i32);
                edits.blocks.push([after.x * 16 + x, section_y * 16 + y, after.z * 16 + z]);
            }
        }
    }
    edits
}

fn state(id: u32) -> BlockState {
    u16::try_from(id).ok().and_then(BlockState::from_id).unwrap_or(BlockState::AIR)
}

impl Level {
    pub(in crate::world) fn light_generated(&mut self, pos: (i32, i32), held: bool) {
        self.load_light_chunk(pos.0, pos.1, held);
    }

    pub(in crate::world) fn light_blocks_settled(&mut self, pos: (i32, i32)) {
        if self.light.status.contains_key(&pos) {
            let initialized = self.light.is_initialized(pos);
            self.send_light(LightCmd::Settled { pos }, 0, initialized);
        }
    }

    pub(in crate::world) fn light_step(&mut self, pos: (i32, i32)) {
        self.send_light(LightCmd::Step { pos }, 0, true);
        self.update_light();
    }

    pub(in crate::world) fn light_precomputed(&mut self, pos: (i32, i32), sources: ChunkSkyLightSources, blocks: LightBlocks) {
        self.light.precomputed.insert(pos, (sources, blocks));
    }

    pub(in crate::world) fn light_returned(
        &mut self,
        pos: (i32, i32),
        edits: LightEdits,
        sources: ChunkSkyLightSources,
        blocks: LightBlocks,
    ) {
        if !self.light.status.contains_key(&pos) {
            return;
        }
        let tasks = edits.sections.len() + edits.blocks.len();
        self.send_light(LightCmd::Returned { pos, blocks, sources, edits }, tasks, true);
        self.retry_light_sync();
    }

    pub(in crate::world) fn light_untouched(&mut self, pos: (i32, i32)) {
        if !self.light.status.contains_key(&pos) {
            return;
        }
        self.send_light(LightCmd::Settled { pos }, 0, true);
        self.retry_light_sync();
    }

    pub(in crate::world) fn forget_light(&mut self, pos: (i32, i32)) {
        self.light.precomputed.remove(&pos);
        if self.light.status.remove(&pos).is_some() {
            self.send_light(LightCmd::Forget { pos }, 1, true);
        }
    }

    pub(in crate::world) fn sync_column_light(&mut self, pos: (i32, i32)) {
        if self.light.status.contains_key(&pos) {
            self.light_column_now(pos);
        }
    }
}

pub(super) fn forget(engine: &mut LevelLightEngine, chunks: &impl LightChunkGetter, x: i32, z: i32) {
    engine.retain_data(x, z, false);
    engine.set_light_enabled(chunks, x, z, false);
    for section_y in engine.min_light_section()..engine.max_light_section() {
        for layer in [LightLayer::Block, LightLayer::Sky] {
            engine.queue_section_data(layer, x, section_y, z, None);
        }
    }
    let min_section = engine.min_section_y();
    for section_y in min_section..min_section + engine.section_count() {
        engine.update_section_status(x, section_y, z, true);
    }
}
