
use calcite_data::BlockState;
use calcite_lighting::ChunkBlocks;
use calcite_world::{Chunk, Container, Palette, Section};

pub struct LightBlocks {
    min_section_y: i32,
    sections: Vec<Option<Container>>,
}

impl LightBlocks {
    pub fn from_chunk(chunk: &Chunk) -> LightBlocks {
        LightBlocks {
            min_section_y: chunk.min_y >> 4,
            sections: chunk
                .sections
                .iter()
                .map(|section| (!section.has_only_air()).then(|| section.blocks.clone()))
                .collect(),
        }
    }

    pub(super) fn set_section(&mut self, index: usize, blocks: Option<Container>) {
        if let Some(slot) = self.sections.get_mut(index) {
            *slot = blocks;
        }
    }
}

impl ChunkBlocks for LightBlocks {
    #[inline(always)]
    fn min_section_y(&self) -> i32 {
        self.min_section_y
    }

    #[inline(always)]
    fn section_count(&self) -> usize {
        self.sections.len()
    }

    #[inline(always)]
    fn has_only_air(&self, section: usize) -> bool {
        self.sections[section].is_none()
    }

    #[inline(always)]
    fn block_state(&self, local_x: i32, y: i32, local_z: i32) -> BlockState {
        let index = (y >> 4) - self.min_section_y;
        if (index as u32) >= (self.sections.len() as u32) {
            return BlockState::AIR;
        }
        match &self.sections[index as usize] {
            None => BlockState::AIR,
            Some(blocks) => state(blocks.get(((((y & 15) << 4 | local_z) << 4) | local_x) as usize)),
        }
    }

    fn may_emit_light(&self, section: usize) -> bool {
        let Some(blocks) = &self.sections[section] else {
            return false;
        };
        match blocks.palette() {
            Palette::Single(id) => emits_light(id),
            Palette::Indirect(entries) => entries.iter().any(emits_light),
            Palette::Global => true,
        }
    }

    fn for_each_light_emitter(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        let Some(blocks) = &self.sections[section] else {
            return;
        };
        for_each_light_emitter_in(blocks, visit);
    }

    fn for_each_in_section(&self, section: usize, mut visit: impl FnMut(usize, BlockState)) {
        let Some(blocks) = &self.sections[section] else {
            for index in 0..4096 {
                visit(index, BlockState::AIR);
            }
            return;
        };
        for_each_in_container(blocks, visit);
    }

    fn section_blocks(&self, section: usize, out: &mut [u32; 4096]) -> Option<u32> {
        let Some(blocks) = &self.sections[section] else {
            return Some(u32::from(BlockState::AIR.id()));
        };
        if let Palette::Single(id) = blocks.palette() {
            return Some(id);
        }
        blocks.unpack_into(out);
        None
    }
}

fn for_each_light_emitter_in(blocks: &Container, mut visit: impl FnMut(usize, BlockState)) {
    match blocks.palette() {
        Palette::Single(id) => {
            let block = state(id);
            if block.light().emission() != 0 {
                for index in 0..4096 {
                    visit(index, block);
                }
            }
        }
        Palette::Indirect(entries) if entries.len() <= 256 => {
            let mut emitters = [None::<BlockState>; 256];
            let mut any = false;
            for (slot, id) in entries.iter().enumerate() {
                let block = state(id);
                if block.light().emission() != 0 {
                    emitters[slot] = Some(block);
                    any = true;
                }
            }
            if !any {
                return;
            }
            let bits = usize::from(blocks.bits());
            if bits == 0 {
                return;
            }
            let mask = (1u64 << bits) - 1;
            let per_long = 64 / bits;
            let mut index = 0usize;
            blocks.with_words(|words| {
                for &long in words {
                    let count = per_long.min(4096 - index);
                    let mut word = long;
                    for _ in 0..count {
                        let pid = (word & mask) as usize;
                        word >>= bits;
                        if pid < entries.len()
                            && let Some(block) = emitters[pid]
                        {
                            visit(index, block);
                        }
                        index += 1;
                    }
                }
            });
        }
        _ => {
            let mut ids = [0u32; 4096];
            blocks.unpack_into(&mut ids);
            for (index, &id) in ids.iter().enumerate() {
                let block = state(id);
                if block.light().emission() != 0 {
                    visit(index, block);
                }
            }
        }
    }
}

fn for_each_in_container(blocks: &Container, mut visit: impl FnMut(usize, BlockState)) {
    if let Palette::Single(id) = blocks.palette() {
        let block = state(id);
        for index in 0..4096 {
            visit(index, block);
        }
        return;
    }
    let mut ids = [0u32; 4096];
    blocks.unpack_into(&mut ids);
    for (index, &id) in ids.iter().enumerate() {
        visit(index, state(id));
    }
}

#[derive(Clone, Copy)]
pub(super) struct ChunkView<'a> {
    min_y: i32,
    sections: &'a [Section],
}

impl<'a> ChunkView<'a> {
    pub(super) fn of(chunk: &'a Chunk) -> ChunkView<'a> {
        ChunkView { min_y: chunk.min_y, sections: &chunk.sections }
    }
}

impl ChunkBlocks for ChunkView<'_> {
    #[inline(always)]
    fn min_section_y(&self) -> i32 {
        self.min_y >> 4
    }

    #[inline(always)]
    fn section_count(&self) -> usize {
        self.sections.len()
    }

    #[inline(always)]
    fn has_only_air(&self, section: usize) -> bool {
        self.sections[section].has_only_air()
    }

    #[inline(always)]
    fn block_state(&self, local_x: i32, y: i32, local_z: i32) -> BlockState {
        let index = usize::try_from((y - self.min_y) >> 4).ok();
        match index.and_then(|index| self.sections.get(index)) {
            None => BlockState::AIR,
            Some(section) if section.has_only_air() => BlockState::AIR,
            Some(section) => state(section.blocks.get(((((y & 15) << 4 | local_z) << 4) | local_x) as usize)),
        }
    }

    fn may_emit_light(&self, section: usize) -> bool {
        match self.sections[section].blocks.palette() {
            Palette::Single(id) => emits_light(id),
            Palette::Indirect(entries) => entries.iter().any(emits_light),
            Palette::Global => true,
        }
    }

    fn for_each_light_emitter(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        for_each_light_emitter_in(&self.sections[section].blocks, visit);
    }

    fn for_each_in_section(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        for_each_in_container(&self.sections[section].blocks, visit);
    }

    fn section_blocks(&self, section: usize, out: &mut [u32; 4096]) -> Option<u32> {
        let blocks = &self.sections[section].blocks;
        if let Palette::Single(id) = blocks.palette() {
            return Some(id);
        }
        blocks.unpack_into(out);
        None
    }
}

fn state(id: u32) -> BlockState {
    u16::try_from(id).ok().and_then(BlockState::from_id).unwrap_or(BlockState::AIR)
}

fn emits_light(id: u32) -> bool {
    state(id).light().emission() != 0
}
