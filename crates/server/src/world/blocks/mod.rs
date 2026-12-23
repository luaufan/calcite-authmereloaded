mod changes;
mod chests;
mod hooks;
mod updater;

use std::mem;
use std::sync::{Arc, LazyLock};

use calcite_data::{Block, BlockState, Direction, MAX_CHUNK_COORDINATE, registry};
use calcite_random::RandomSource;
use calcite_world::Chunk;

use calcite_loot::EntityParams;
use calcite_worldgen::feature::LevelReader;
use calcite_physics::{CollisionContext, entity_can_stand_on_face};

use super::drops::LootBreaker;
use super::game_events::{BLOCK_DESTROY, Context, Source};
use super::interaction::{Effect, block_center};
use super::chunk_map::{FullStatus, RULES};
use super::{Level, Slot};
use changes::Changes;
use updater::Updater;

pub use changes::{ChunkChanges, section_block};
pub use chests::{ChestHalves, blocked_by_block, cat_seat, chest_blocked, chest_halves, chest_is_first, chest_partner};

pub type Pos = [i32; 3];

pub const UPDATE_NEIGHBORS: u32 = 1;
pub const UPDATE_CLIENTS: u32 = 2;
pub const UPDATE_ALL: u32 = UPDATE_NEIGHBORS | UPDATE_CLIENTS;
pub const UPDATE_INVISIBLE: u32 = 4;
pub const UPDATE_IMMEDIATE: u32 = 8;
pub const UPDATE_ALL_IMMEDIATE: u32 = UPDATE_ALL | UPDATE_IMMEDIATE;
pub const UPDATE_KNOWN_SHAPE: u32 = 16;
pub const UPDATE_SUPPRESS_DROPS: u32 = 32;
pub const UPDATE_MOVE_BY_PISTON: u32 = 64;
pub const UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE: u32 = 128;
pub const UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS: u32 = 256;
pub const UPDATE_SKIP_ON_PLACE: u32 = 512;
pub const UPDATE_SKIP_ALL_SIDE_EFFECTS: u32 = 816;
pub const UPDATE_LIMIT: i32 = 512;

const WORLD_BOUND: i32 = 30_000_000;
const SOUND_EVENTS: &str = "minecraft:sound_event";
const ITEMS: &str = "minecraft:item";
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

static VOID_AIR: LazyLock<BlockState> = LazyLock::new(|| named("minecraft:void_air").default_state());
static COMPARATOR: LazyLock<Block> = LazyLock::new(|| named("minecraft:comparator"));

pub(crate) fn named(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("{name} is a vanilla block"))
}

pub(crate) fn sound_event(name: &str) -> u32 {
    registry(SOUND_EVENTS)
        .and_then(|events| events.id_of(name))
        .and_then(|id| u32::try_from(id).ok())
        .unwrap_or_else(|| panic!("{name} is a vanilla sound"))
}


pub(crate) fn item_named(name: &str) -> u32 {
    registry(ITEMS)
        .and_then(|items| items.id_of(name))
        .and_then(|id| u32::try_from(id).ok())
        .unwrap_or_else(|| panic!("{name} is a vanilla item"))
}

pub struct LevelBlocks {
    updater: Updater,
    changes: Changes,
    effects: Vec<Effect>,
    reaching_effects: usize,
    #[cfg(test)]
    pub log: Vec<(Pos, BlockState)>,
}

impl LevelBlocks {
    pub fn new() -> LevelBlocks {
        LevelBlocks {
            updater: Updater::default(),
            changes: Changes::default(),
            effects: Vec::new(),
            reaching_effects: 0,
            #[cfg(test)]
            log: Vec::new(),
        }
    }

    pub fn set_max_chained_updates(&mut self, max: i32) {
        self.updater.max = max;
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.reaching_effects = 0;
        mem::take(&mut self.effects)
    }

    pub(in crate::world) fn has_reaching_effects(&self) -> bool {
        self.reaching_effects > 0
    }

    pub(in crate::world) fn effect_count(&self) -> usize {
        self.effects.len()
    }

    pub fn take_changes(&mut self) -> Vec<ChunkChanges> {
        self.changes.take()
    }
}

impl Level {
    pub fn min_y(&self) -> i32 {
        self.dimension_type.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.dimension_type.min_y + self.dimension_type.height - 1
    }

    pub fn is_inside_build_height(&self, y: i32) -> bool {
        y >= self.min_y() && y <= self.max_y()
    }

    pub fn is_in_valid_bounds(&self, [x, y, z]: Pos) -> bool {
        self.is_inside_build_height(y) && (x >> 4).abs().max((z >> 4).abs()) <= MAX_CHUNK_COORDINATE
    }

    pub fn is_in_world_bounds(&self, [x, y, z]: Pos) -> bool {
        let horizontal = |value: i32| (-WORLD_BOUND..WORLD_BOUND).contains(&value);
        self.is_inside_build_height(y) && horizontal(x) && horizontal(z)
    }

    pub fn has_chunk(&self, x: i32, z: i32) -> bool {
        self.chunk_map.has_chunk((x, z)) && self.chunks.contains_key(&(x, z))
    }

    pub fn has_chunk_now(&self, x: i32, z: i32) -> bool {
        let loaded = self.has_chunk(x, z);
        if loaded {
            self.chunk_reads.peek((x, z), true);
        }
        loaded
    }

    pub fn chunk_without_loading(&self, x: i32, z: i32) -> Option<&Chunk> {
        let chunk = self.loaded_chunk(x, z);
        self.chunk_reads.peek((x, z), chunk.is_some());
        chunk
    }

    pub fn is_loaded(&self, pos: Pos) -> bool {
        self.is_in_valid_bounds(pos) && self.has_chunk_at(pos)
    }

    pub fn has_chunk_at(&self, [x, _, z]: Pos) -> bool {
        self.has_chunk(x >> 4, z >> 4)
    }

    pub fn loaded_and_entity_can_stand_on_face(&self, pos: Pos, context: &CollisionContext, face: Direction) -> bool {
        self.is_inside_build_height(pos[1]) && self.has_chunk_at(pos) && entity_can_stand_on_face(self.block(pos), self, pos, context, face)
    }

    pub fn has_chunks_at(&self, [x0, y0, z0]: Pos, [x1, y1, z1]: Pos) -> bool {
        if y1 < self.min_y() || y0 > self.max_y() {
            return false;
        }
        self.has_columns_at([x0, z0], [x1, z1])
    }

    pub fn has_columns_at(&self, [x0, z0]: [i32; 2], [x1, z1]: [i32; 2]) -> bool {
        (x0 >> 4..=x1 >> 4).all(|x| (z0 >> 4..=z1 >> 4).all(|z| self.has_chunk(x, z)))
    }

    pub fn block(&self, [x, y, z]: Pos) -> BlockState {
        if !self.is_in_valid_bounds([x, y, z]) {
            return *VOID_AIR;
        }
        if let Some(state) = self.chunks.remembered([x, y, z]) {
            self.touch_chunk((x >> 4, z >> 4));
            return state;
        }
        match self.chunks.get(&(x >> 4, z >> 4)) {
            Some(Slot { chunk, .. }) => {
                self.touch_chunk((x >> 4, z >> 4));
                let state = chunk.block((x & 15) as usize, y, (z & 15) as usize);
                self.chunks.remember([x, y, z], state);
                state
            }
            _ => {
                self.chunk_reads.miss((x >> 4, z >> 4));
                BlockState::AIR
            }
        }
    }

    pub fn conducts_redstone(&self, pos: Pos) -> bool {
        let [x, y, z] = pos;
        let known = self.is_in_valid_bounds(pos).then(|| self.chunks.get(&(x >> 4, z >> 4))).flatten().and_then(|Slot { chunk, .. }| {
            let section = chunk.sections.get(chunk.section_index(y)?)?;
            section.conducts_redstone(((y & 15) << 8 | (z & 15) << 4 | (x & 15)) as usize)
        });
        match known {
            Some(conducts) => {
                self.touch_chunk((x >> 4, z >> 4));
                conducts
            }
            None => self.redstone_conductor(self.block(pos), pos),
        }
    }

    pub(in crate::world) fn chunk_blocks(&self, key: (i32, i32)) -> Option<impl Fn(Pos) -> BlockState + '_> {
        let Slot { chunk, .. } = self.chunks.get(&key)?;
        let (min_y, max_y, outside) = (self.min_y(), self.max_y(), *VOID_AIR);
        Some(move |[x, y, z]: Pos| if y < min_y || y > max_y { outside } else { chunk.block((x & 15) as usize, y, (z & 15) as usize) })
    }

    fn loaded_block(&self, [x, y, z]: Pos) -> Option<BlockState> {
        let key = (x >> 4, z >> 4);
        if !self.chunk_map.has_chunk(key) {
            return None;
        }
        let Slot { chunk, .. } = self.chunks.get(&key)?;
        if !self.is_in_valid_bounds([x, y, z]) {
            return Some(*VOID_AIR);
        }
        self.touch_chunk(key);
        Some(chunk.block((x & 15) as usize, y, (z & 15) as usize))
    }

    pub fn chunk_for_reading(&self, x: i32, z: i32) -> Option<&Chunk> {
        let chunk = self.loaded_chunk(x, z);
        if chunk.is_none() {
            self.chunk_reads.miss((x, z));
        }
        chunk
    }

    pub fn block_updated(&mut self, pos: Pos) {
        if self.chunk_map.recent_statuses((pos[0] >> 4, pos[2] >> 4)).promoted < FullStatus::BlockTicking {
            return;
        }
        let (min_y, sections) = (self.min_y(), self.dimension_type.section_count());
        self.blocks.changes.block_changed(pos, min_y, sections);
    }

    pub fn is_empty_block(&self, pos: Pos) -> bool {
        self.block(pos).is_air()
    }

    pub fn set_block(&mut self, pos: Pos, state: BlockState, flags: u32) -> bool {
        self.set_block_limited(pos, state, flags, UPDATE_LIMIT)
    }

    pub fn remove_block(&mut self, pos: Pos) {
        let left = self.block(pos).fluid_block();
        self.set_block(pos, left, UPDATE_ALL);
    }

    fn allows_block_ticking(&mut self, chunk: (i32, i32)) -> bool {
        self.refresh_read_levels();
        self.chunk_map.recent_statuses(chunk).allowed >= FullStatus::BlockTicking
    }

    pub fn touch_chunk(&self, chunk: (i32, i32)) {
        self.chunk_reads.touch(chunk, || self.chunk_map.level(chunk) > RULES.levels.full);
    }

    pub fn set_block_limited(&mut self, pos: Pos, state: BlockState, flags: u32, limit: i32) -> bool {
        if !self.is_in_valid_bounds(pos) {
            return false;
        }
        let chunk = (pos[0] >> 4, pos[2] >> 4);
        if !self.chunk_reads.knows(chunk) && self.loaded_chunk(chunk.0, chunk.1).is_some() {
            self.touch_chunk(chunk);
        }
        self.refresh_read_levels();
        let side_effects = flags & UPDATE_SKIP_BLOCK_ENTITY_SIDE_EFFECTS == 0;
        let Some(old) = self.set_chunk_block(pos, state, side_effects) else {
            return false;
        };
        let moved = flags & UPDATE_MOVE_BY_PISTON != 0;
        if (old.block() != state.block() || crate::world::rails::is_rail_block(state)) && (flags & UPDATE_NEIGHBORS != 0 || moved) {
            self.affect_neighbors_after_removal(old, pos, moved);
        }
        if self.block(pos).block() != state.block() {
            return false;
        }
        if flags & UPDATE_SKIP_ON_PLACE == 0 {
            self.on_place(state, pos, old, moved);
        }
        if self.block(pos) != state {
            return true;
        }
        if flags & UPDATE_CLIENTS != 0 && self.allows_block_ticking(chunk) {
            self.send_block_updated(pos);
            self.note_reshaped(pos, old, state);
        }
        if flags & UPDATE_NEIGHBORS != 0 {
            self.update_neighbors_at(pos, old.block());
            if state.has_analog_output_signal() {
                self.update_neighbour_for_output_signal(pos, state.block());
            }
        }
        if flags & UPDATE_KNOWN_SHAPE == 0 && limit > 0 {
            let neighbour_flags = flags & !(UPDATE_NEIGHBORS | UPDATE_SUPPRESS_DROPS);
            self.update_indirect_neighbour_shapes(old, pos, neighbour_flags, limit - 1);
            self.update_neighbour_shapes(state, pos, neighbour_flags, limit - 1);
            self.update_indirect_neighbour_shapes(state, pos, neighbour_flags, limit - 1);
        }
        self.update_poi(pos, old, state);
        true
    }

    fn set_chunk_block(&mut self, [x, y, z]: Pos, state: BlockState, side_effects: bool) -> Option<BlockState> {
        let Slot { chunk, packet, .. } = self.chunks.block_mut([x, y, z])?;
        let chunk = Arc::make_mut(chunk);
        let changed = chunk.set_block((x & 15) as usize, y, (z & 15) as usize, state)?;
        let old = changed.old;
        #[cfg(test)]
        self.blocks.log.push(([x, y, z], state));
        *packet = None;
        self.wire_inputs_written([x, y, z]);
        self.note_rewritten([x, y, z], old);
        self.update_block_entity([x, y, z], old, state, side_effects);
        if changed.emptiness_changed {
            self.forget_neighbour_packets(x >> 4, z >> 4);
        }
        self.mark_unsaved((x >> 4, z >> 4));
        self.light_block_changed([x, y, z], old, state, changed.emptiness_changed);
        Some(old)
    }

    fn forget_neighbour_packets(&mut self, x: i32, z: i32) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                if let Some(crate::world::chunk_slots::Kept { packet, .. }) = self.chunks.kept_mut(&(x + dx, z + dz)) {
                    *packet = None;
                }
            }
        }
    }

    pub fn destroy_block(&mut self, pos: Pos, drop: bool, limit: i32) -> bool {
        self.destroy(pos, drop.then_some(None), limit, None)
    }

    pub fn destroy_block_by(&mut self, pos: Pos, breaker: Source, facts: Option<&EntityParams>) -> bool {
        self.destroy(pos, Some(Some(breaker)), UPDATE_LIMIT, facts)
    }

    fn destroy(&mut self, pos: Pos, drop_by: Option<Option<Source>>, limit: i32, facts: Option<&EntityParams>) -> bool {
        let state = self.block(pos);
        if state.is_air() {
            return false;
        }
        if let Some(kind) = state.block().destroy_event() {
            self.level_event(kind, pos, i32::from(state.id()));
        }
        let breaker = drop_by.flatten();
        if drop_by.is_some() {
            let looting = match (breaker, facts) {
                (Some(_), Some(facts)) => LootBreaker::Known(facts),
                (Some(_), None) => LootBreaker::Unseen,
                (None, _) => LootBreaker::Nobody,
            };
            self.drop_resources_by(state, pos, looting);
        }
        let destroyed = self.set_block_limited(pos, state.fluid_block(), UPDATE_ALL, limit);
        if destroyed {
            self.block_game_event(BLOCK_DESTROY, pos, Context::of(breaker, Some(state)));
        }
        destroyed
    }

    pub(in crate::world) fn queue_effect(&mut self, effect: Effect) {
        self.blocks.reaching_effects += usize::from(effect.reaches_entities());
        self.blocks.effects.push(effect);
    }

    pub fn update_neighbours_on_block_set(&mut self, pos: Pos, old: BlockState) {
        let state = self.block(pos);
        if old.block() != state.block() {
            self.affect_neighbors_after_removal(old, pos, false);
        }
        self.update_neighbors_at(pos, state.block());
        if state.has_analog_output_signal() {
            self.update_neighbour_for_output_signal(pos, state.block());
        }
    }

    pub fn update_from_neighbour_shapes_ticking(&mut self, state: BlockState, pos: Pos) -> BlockState {
        let mut state = state;
        for direction in calcite_worldgen::feature::shape::UPDATE_SHAPE_ORDER {
            let neighbour = self.block(direction.relative(pos));
            state = self.update_shape_ticking(state, pos, direction, neighbour);
        }
        state
    }

    pub(in crate::world) fn update_shape_ticking(&mut self, state: BlockState, pos: Pos, direction: Direction, neighbour: BlockState) -> BlockState {
        calcite_worldgen::feature::shape::update_shape(self, state, pos, direction, neighbour)
    }

    pub(in crate::world) fn update_or_destroy(&mut self, old: BlockState, new: BlockState, pos: Pos, flags: u32, limit: i32) {
        if new == old {
            return;
        }
        if new.is_air() {
            self.destroy_block(pos, flags & UPDATE_SUPPRESS_DROPS == 0, limit);
        } else {
            self.set_block_limited(pos, new, flags & !UPDATE_SUPPRESS_DROPS, limit);
        }
    }

    pub fn update_neighbour_for_output_signal(&mut self, pos: Pos, block: Block) {
        let quiet = self.no_comparators_beside(pos);
        self.update_output_signal_neighbours(pos, block, quiet);
    }

    pub(in crate::world) fn update_output_signal_neighbours(&mut self, pos: Pos, block: Block, quiet: bool) {
        let own = (pos[0] >> 4, pos[2] >> 4);
        for direction in HORIZONTAL {
            let beside = direction.relative(pos);
            let behind = direction.relative(beside);
            if quiet && (behind[0] >> 4, behind[2] >> 4) == own && self.chunk_reads.knows(own) {
                continue;
            }
            let Some(state) = self.loaded_block(beside) else {
                continue;
            };
            if state.block() == *COMPARATOR {
                self.neighbor_changed(state, beside, block);
            } else if self.redstone_conductor(state, beside) {
                let state = self.block(behind);
                if state.block() == *COMPARATOR {
                    self.neighbor_changed(state, behind, block);
                }
            }
        }
    }

    fn no_comparators_beside(&self, pos: Pos) -> bool {
        let Some(Slot { chunk, .. }) = self.chunks.get(&(pos[0] >> 4, pos[2] >> 4)) else {
            return false;
        };
        no_comparators_at(chunk, pos[1])
    }

    pub fn send_block_updated(&mut self, pos: Pos) {
        let [x, y, z] = pos;
        self.path_types.get_mut().invalidate(x, y, z);
        self.note_sent(pos);
        self.block_updated(pos);
    }

    pub fn level_event(&mut self, kind: i32, pos: Pos, data: i32) {
        self.blocks.effects.push(Effect::Event {
            kind,
            pos,
            data,
            from_actor: false,
        });
    }

    pub fn play_sound(&mut self, event: impl Into<calcite_data::SoundEvent>, pos: Pos, volume: f32, pitch: f32) {
        self.play_sound_at(event, block_center(pos), volume, pitch, false);
    }

    pub fn play_sound_at(&mut self, event: impl Into<calcite_data::SoundEvent>, position: [f64; 3], volume: f32, pitch: f32, from_actor: bool) {
        let seed = self.sound_seeds.borrow_mut().next_long();
        self.blocks.effects.push(Effect::Sound {
            event: event.into(),
            position,
            volume,
            pitch,
            seed,
            from_actor,
        });
    }
}

pub(in crate::world) fn no_comparators_at(chunk: &Chunk, y: i32) -> bool {
    usize::try_from((y - chunk.min_y) >> 4).ok().and_then(|index| chunk.sections.get(index)).is_some_and(|section| !section.has_comparators())
}
