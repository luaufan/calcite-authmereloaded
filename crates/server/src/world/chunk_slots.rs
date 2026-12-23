use std::cell::Cell;
use std::ops::Deref;
use std::sync::Arc;

use calcite_data::BlockState;
use calcite_world::Chunk;

use super::block_entities::BlockEntities;
use super::blocks::Pos;
use super::chunk_stamps::ChunkStamps;
use super::{Slot, pos_hash, worldgen_heights};

type ChunkPos = (i32, i32);

const REMEMBERED: usize = 512;
const STATE_BITS: u32 = 16;

#[derive(Clone, Copy)]
struct Remembered {
    pos: u64,
    stamp: u64,
}

pub(super) struct ChunkSlots {
    map: pos_hash::PosMap<ChunkPos, Slot>,
    generation: u64,
    writes: u64,
    rewrites: u64,
    stamps: ChunkStamps,
    remembered: Box<[Cell<Remembered>]>,
}

pub(super) struct Kept<'a> {
    pub chunk: &'a Arc<Chunk>,
    pub entities: &'a mut BlockEntities,
    pub packet: &'a mut Option<std::sync::Weak<crate::messages::SharedPacket>>,
    pub unsaved: &'a mut bool,
    pub imposter: &'a mut bool,
    pub worldgen_heights: &'a mut worldgen_heights::WorldgenHeights,
    pub inhabited_time: i64,
}

impl Default for ChunkSlots {
    fn default() -> ChunkSlots {
        let empty = Remembered { pos: 0, stamp: 0 };
        ChunkSlots { map: pos_hash::PosMap::default(), generation: 1, writes: 1, rewrites: 1, stamps: ChunkStamps::default(), remembered: (0..REMEMBERED).map(|_| Cell::new(empty)).collect() }
    }
}

impl Deref for ChunkSlots {
    type Target = pos_hash::PosMap<ChunkPos, Slot>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl ChunkSlots {
    pub fn get_mut(&mut self, pos: &ChunkPos) -> Option<&mut Slot> {
        self.rewritten(*pos);
        self.map.get_mut(pos)
    }

    pub fn insert(&mut self, pos: ChunkPos, slot: Slot) -> Option<Slot> {
        self.rewritten(pos);
        self.map.insert(pos, slot)
    }

    pub fn remove(&mut self, pos: &ChunkPos) -> Option<Slot> {
        self.rewritten(*pos);
        self.map.remove(pos)
    }

    fn rewritten(&mut self, pos: ChunkPos) {
        self.generation += 1;
        self.rewrites += 1;
        self.written(pos);
    }

    fn written(&mut self, pos: ChunkPos) {
        self.writes += 1;
        self.stamps.mark(pos, self.writes);
    }

    pub fn quiet_since(&self, pos: ChunkPos, writes: u64) -> bool {
        self.stamps.quiet_since(pos, writes)
    }

    pub fn relight(&mut self, pos: &ChunkPos) -> Option<&mut Slot> {
        self.map.get_mut(pos)
    }

    pub fn compact(&mut self, pos: &ChunkPos) {
        if let Some(chunk) = self.map.get_mut(pos).and_then(|slot| Arc::get_mut(&mut slot.chunk)) {
            chunk.compact();
        }
    }

    pub fn inhabit(&mut self, pos: &ChunkPos) {
        if let Some(Slot { inhabited_time, .. }) = self.map.get_mut(pos) {
            *inhabited_time += 1;
        }
    }

    pub fn kept_mut(&mut self, pos: &ChunkPos) -> Option<Kept<'_>> {
        self.map.get_mut(pos).map(kept)
    }

    pub fn kept_pair_mut(&mut self, first: &ChunkPos, second: &ChunkPos) -> Option<(Kept<'_>, Kept<'_>)> {
        if first == second {
            return None;
        }
        let [Some(first), Some(second)] = self.map.get_disjoint_mut([first, second]) else {
            return None;
        };
        Some((kept(first), kept(second)))
    }

    pub fn writes(&self) -> u64 {
        self.writes
    }

    pub fn rewrites(&self) -> u64 {
        self.rewrites
    }

    pub fn block_mut(&mut self, block: Pos) -> Option<&mut Slot> {
        self.written((block[0] >> 4, block[2] >> 4));
        let cell = &self.remembered[slot_of(block)];
        if cell.get().pos == packed(block) {
            cell.set(Remembered { pos: 0, stamp: 0 });
        }
        self.map.get_mut(&(block[0] >> 4, block[2] >> 4))
    }

    pub fn remembered(&self, block: Pos) -> Option<BlockState> {
        let entry = self.remembered[slot_of(block)].get();
        (entry.stamp >> STATE_BITS == self.generation && entry.pos == packed(block)).then(|| BlockState::from_report_id(entry.stamp as u16))
    }

    pub fn remember(&self, block: Pos, state: BlockState) {
        self.remembered[slot_of(block)].set(Remembered { pos: packed(block), stamp: self.generation << STATE_BITS | u64::from(state.id()) });
    }
}

fn slot_of([x, y, z]: Pos) -> usize {
    let mixed = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77) ^ (y as u32).wrapping_mul(0xC2B2_AE3D);
    (mixed >> 23) as usize % REMEMBERED
}

fn packed([x, y, z]: Pos) -> u64 {
    (x as u64 & 0x3FF_FFFF) << 38 | (z as u64 & 0x3FF_FFFF) << 12 | (y as u64 & 0xFFF)
}

fn kept(slot: &mut Slot) -> Kept<'_> {
    let Slot { chunk, entities, packet, unsaved, imposter, worldgen_heights, inhabited_time } = slot;
    Kept { chunk, entities, packet, unsaved, imposter, worldgen_heights, inhabited_time: *inhabited_time }
}
