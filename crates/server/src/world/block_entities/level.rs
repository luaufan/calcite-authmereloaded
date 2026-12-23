use std::mem;
use std::sync::Arc;

use calcite_data::{BlockState, identifier};
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};
use calcite_world::Chunk;

use super::{BlockEntities, BlockEntity, Data, Loading, Pos, created_with_block, int_or, type_id, type_name};
use crate::log;
use crate::world::interaction::has_tag;
use crate::world::worldgen_heights::WorldgenHeights;
use crate::world::blocks::no_comparators_at;
use crate::world::{Level, Slot};

const DUMMY: &str = "DUMMY";
const SHULKER_BOX: &str = "minecraft:shulker_box";
const BLOCK_ENTITY_DATA: &str = "minecraft:block_entity_data";
const OP_ONLY_DATA: [&str; 6] = [
    "minecraft:command_block",
    "minecraft:lectern",
    "minecraft:sign",
    "minecraft:hanging_sign",
    "minecraft:mob_spawner",
    "minecraft:trial_spawner",
];

const KEPT_ACROSS: [&str; 2] = ["minecraft:copper_chests", "minecraft:copper_golem_statues"];

#[derive(Clone, Copy)]
enum Farewell {
    Beacon,
    Jukebox(BlockState),
}

impl Farewell {
    fn of(entity: &BlockEntity) -> Option<Farewell> {
        match entity.data {
            Data::Beacon(_) => Some(Farewell::Beacon),
            Data::Jukebox(_) => Some(Farewell::Jukebox(entity.state)),
            _ => None,
        }
    }
}

impl Level {
    pub fn loaded_in_level(&mut self, pos: Pos) {
        self.sign_loaded(pos);
        self.command_block_loaded(pos);
        self.structure_block_loaded(pos);
        self.lectern_loaded(pos);
        self.jukebox_loaded(pos);
    }
}

pub fn item_data_present(stack: &ItemStack) -> bool {
    stack.component(BLOCK_ENTITY_DATA).is_some()
}

pub fn item_data_contains(stack: &ItemStack, key: &str) -> bool {
    let Some(Value::Record(fields)) = stack.component(BLOCK_ENTITY_DATA) else {
        return false;
    };
    matches!(&fields[1], Value::Nbt(Tag::Compound(data)) if data.get(key).is_some())
}

impl Level {
    pub(in crate::world) fn insert_loaded(&mut self, position: (i32, i32), mut chunk: Arc<Chunk>, imposter: bool) {
        let (tags, planned, saved) = match Arc::get_mut(&mut chunk) {
            Some(chunk) => (
                mem::take(&mut chunk.block_entities),
                chunk.kept.planned_ticks.take(),
                [chunk.kept.block_ticks.take(), chunk.kept.fluid_ticks.take()],
            ),
            None => (Vec::new(), None, [None, None]),
        };
        self.check_poi_consistency(position, &chunk);
        match planned {
            Some(planned) => self.add_planned_ticks(position, *planned),
            None => self.add_tick_containers(position, saved),
        }
        let mut entities = BlockEntities::default();
        for tag in &tags {
            if let Some(entity) = load_from_chunk(&chunk, position, tag) {
                entities.insert(entity);
            }
        }
        for entity in entities.iter() {
            self.tickers.update(entity.pos, entity.kind, entity.state);
            self.game_listeners.bind(entity.pos, entity.kind);
            self.note_stale_vibration(entity);
        }
        let worldgen_heights = WorldgenHeights::saved(&chunk.kept.worldgen_heightmaps);
        let inhabited_time = chunk.kept.inhabited_time;
        let slot = Slot {
            chunk,
            entities,
            packet: None,
            unsaved: false,
            imposter,
            worldgen_heights,
            inhabited_time,
        };
        self.chunks.insert(position, slot);
    }

    pub fn load_item_data(&mut self, pos: Pos, stack: &ItemStack, game_master: bool) {
        let Some(Value::Record(fields)) = stack.component(BLOCK_ENTITY_DATA) else {
            return;
        };
        let (Value::Reference(kind), Value::Nbt(Tag::Compound(data))) = (&fields[0], &fields[1]) else {
            unreachable!("block entity data is a type and a compound");
        };
        let Some(entity) = self.block_entity_mut(pos) else {
            return;
        };
        if u32::from(entity.kind) != *kind || OP_ONLY_DATA.contains(&type_name(entity.kind)) && !game_master {
            return;
        }
        let old = entity.save_custom_only();
        let mut merged = old.clone();
        merged.merge(data);
        if merged == old {
            return;
        }
        entity.load_custom_only(&merged);
        self.loaded_in_level(pos);
        self.block_entity_changed(pos);
    }

    pub fn merge_falling_data(&mut self, pos: Pos, data: &Compound) {
        let Some(entity) = self.block_entity_mut(pos) else {
            return;
        };
        let mut merged = entity.save_without_metadata();
        for (key, value) in data.iter() {
            merged.insert(key.to_owned(), value.clone());
        }
        entity.load(&merged, Loading::InLevel);
        self.loaded_in_level(pos);
        self.block_entity_changed(pos);
    }

    pub fn apply_item_components(&mut self, pos: Pos, stack: &ItemStack) {
        let Some(entity) = self.block_entity_mut(pos) else {
            return;
        };
        entity.apply_components(stack);
        self.block_entity_changed(pos);
    }

    pub fn chunk_block_entities(&self, chunk: (i32, i32)) -> Vec<&BlockEntity> {
        match self.chunks.get(&chunk) {
            Some(Slot { entities, .. }) => entities.iter().collect(),
            _ => Vec::new(),
        }
    }

    pub fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        match self.chunks.get(&(pos[0] >> 4, pos[2] >> 4)) {
            Some(Slot { entities, .. }) => entities.get(pos),
            _ => None,
        }
    }

    pub fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        if !self.is_inside_build_height(pos[1]) {
            return None;
        }
        if self.block_entity(pos).is_some() {
            return self.block_entity_in_chunk(pos);
        }
        let state = self.block(pos);
        let Some(crate::world::chunk_slots::Kept { entities, .. }) = self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) else {
            return None;
        };
        if entities.get(pos).is_none() {
            let kind = state.block_entity_type().filter(|kind| created_with_block(*kind))?;
            entities.insert(BlockEntity::new(kind, pos, state));
            self.tickers.update(pos, kind, state);
            self.game_listeners.bind(pos, kind);
            self.game_listeners.announce(pos, kind);
        }
        self.block_entity_in_chunk(pos)
    }

    pub(in crate::world) fn block_entity_in_chunk(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        match self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) {
            Some(crate::world::chunk_slots::Kept { entities, .. }) => entities.get_mut(pos),
            _ => None,
        }
    }

    pub fn set_block_entity(&mut self, entity: BlockEntity) {
        let pos = entity.pos;
        if !self.is_in_valid_bounds(pos) || self.block(pos).block_entity_type() != Some(entity.kind) {
            return;
        }
        let (kind, state) = (entity.kind, self.block(pos));
        if !self.chunks.contains_key(&(pos[0] >> 4, pos[2] >> 4)) {
            return;
        }
        let entity = BlockEntity { state, ..entity };
        self.note_stale_vibration(&entity);
        let Some(crate::world::chunk_slots::Kept { entities, .. }) = self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) else {
            return;
        };
        entities.insert(entity);
        self.tickers.update(pos, kind, state);
        self.game_listeners.bind(pos, kind);
        self.game_listeners.announce(pos, kind);
    }

    pub fn remove_block_entity(&mut self, pos: Pos) {
        if let Some(crate::world::chunk_slots::Kept { entities, .. }) = self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) {
            entities.remove(pos);
        }
        self.tickers.remove(pos);
        self.game_listeners.unbind(pos);
    }

    pub fn block_entity_changed(&mut self, pos: Pos) {
        let key = (pos[0] >> 4, pos[2] >> 4);
        let valid = self.is_in_valid_bounds(pos);
        let Some(crate::world::chunk_slots::Kept { chunk, entities, packet, unsaved, .. }) = self.chunks.kept_mut(&key) else {
            return self.mark_block_entity_changed(pos);
        };
        if !valid || matches!(entities.get(pos).map(|entity| &entity.data), Some(Data::Shelf(_) | Data::Beehive(_))) {
            return self.block_entity_changed_slowly(pos);
        }
        *packet = None;
        self.saving.note_unsaved(key, unsaved);
        let state = chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        let quiet = no_comparators_at(chunk, pos[1]);
        self.touch_chunk(key);
        if !state.is_air() {
            self.update_output_signal_neighbours(pos, state.block(), quiet);
        }
    }

    fn block_entity_changed_slowly(&mut self, pos: Pos) {
        match self.block_entity(pos).map(|entity| &entity.data) {
            Some(Data::Shelf(_)) => return self.shelf_set_changed(pos),
            Some(Data::Beehive(_)) => self.release_hive_beside_fire(pos),
            _ => {}
        }
        self.mark_block_entity_changed(pos);
    }

    pub fn mark_block_entity_changed(&mut self, pos: Pos) {
        self.mark_block_entity_unsaved(pos);
        let state = self.block(pos);
        if !state.is_air() {
            self.update_neighbour_for_output_signal(pos, state.block());
        }
    }

    fn take_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        let Some(crate::world::chunk_slots::Kept { entities, .. }) = self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) else {
            return None;
        };
        let removed = entities.remove(pos);
        self.containers.forget_block(pos);
        self.tickers.remove(pos);
        self.game_listeners.unbind(pos);
        removed
    }

    pub fn mark_block_entity_unsaved(&mut self, pos: Pos) {
        let chunk = (pos[0] >> 4, pos[2] >> 4);
        if let Some(crate::world::chunk_slots::Kept { packet, .. }) = self.chunks.kept_mut(&chunk) {
            *packet = None;
            self.mark_unsaved(chunk);
        }
    }

    fn set_removed(&mut self, pos: Pos, farewell: Farewell) {
        match farewell {
            Farewell::Beacon => self.beacon_removed(pos),
            Farewell::Jukebox(state) => self.jukebox_set_removed(pos, state),
        }
    }

    pub(in crate::world) fn set_chunk_removed(&mut self, chunk: (i32, i32)) {
        let Some(Slot { entities, .. }) = self.chunks.get(&chunk) else {
            return;
        };
        let farewells: Vec<(Pos, Farewell)> =
            entities.iter().filter_map(|entity| {
                self.containers.forget_block(entity.pos);
                Farewell::of(entity).map(|farewell| (entity.pos, farewell))
            }).collect();
        for (pos, farewell) in farewells {
            self.set_removed(pos, farewell);
        }
    }

    pub(in crate::world) fn update_block_entity(&mut self, pos: Pos, old: BlockState, state: BlockState, side_effects: bool) {
        if old.block() != state.block() && old.has_block_entity() && !keeps_block_entity(state, old) {
            if side_effects {
                self.pre_remove_side_effects(pos, old);
            }
            if let Some(farewell) = self.take_block_entity(pos).and_then(|removed| Farewell::of(&removed)) {
                self.set_removed(pos, farewell);
            }
        }
        let current = self.block(pos);
        let Some(crate::world::chunk_slots::Kept { entities, .. }) = self.chunks.kept_mut(&(pos[0] >> 4, pos[2] >> 4)) else {
            return;
        };
        let Some(kind) = state.block_entity_type() else {
            return;
        };
        if current.block() != state.block() {
            return;
        }
        if let Some(existing) = entities.get(pos)
            && existing.kind != kind
        {
            log::warn(&format!(
                "Found mismatched block entity @ {}: type = {}, state = {}",
                block_pos(pos),
                type_name(existing.kind),
                state_name(state)
            ));
            entities.remove(pos);
            self.tickers.remove(pos);
            self.game_listeners.unbind(pos);
        }
        let created = match entities.get_mut(pos) {
            Some(existing) => {
                existing.state = state;
                false
            }
            None if created_with_block(kind) => {
                entities.insert(BlockEntity::new(kind, pos, state));
                true
            }
            None => return,
        };
        self.tickers.update(pos, kind, state);
        self.game_listeners.bind(pos, kind);
        if created {
            self.game_listeners.announce(pos, kind);
        }
    }
}

impl Level {
    fn pre_remove_side_effects(&mut self, pos: Pos, old: BlockState) {
        let Some(entity) = self.block_entity(pos) else {
            return;
        };
        match &entity.data {
            Data::Lectern(_) => return self.lectern_pre_remove(pos, old),
            Data::Jukebox(_) => return self.pop_out_record(pos),
            Data::SculkShrieker(_) => return self.shrieker_pre_remove(pos, old),
            Data::CreakingHeart(_) => return self.creaking_heart_pre_remove(pos),
            _ => {}
        }
        self.spill_contents(pos);
    }

    fn spill_contents(&mut self, pos: Pos) {
        let Some(entity) = self.block_entity(pos) else {
            return;
        };
        if type_name(entity.kind) == SHULKER_BOX {
            return;
        }
        let (furnace, serial) = (matches!(entity.data, Data::Furnace(_)), entity.serial);
        self.unpack_loot(pos, None);
        let Some(items) = self.container_items(pos) else {
            return;
        };
        let spilled: Vec<ItemStack> = items.iter().flatten().filter(|stack| !stack.is_empty()).cloned().collect();
        for stack in spilled {
            self.spill(pos, stack);
        }
        self.note_spilled(pos, serial);
        if furnace {
            self.pop_furnace_experience(pos);
        }
    }
}

fn load_from_chunk(chunk: &Chunk, (chunk_x, chunk_z): (i32, i32), tag: &Compound) -> Option<BlockEntity> {
    let (mut x, y, mut z) = (int_or(tag, "x", 0), int_or(tag, "y", 0), int_or(tag, "z", 0));
    if x >> 4 != chunk_x || z >> 4 != chunk_z {
        log::warn(&format!(
            "Block entity {tag} found in a wrong chunk, expected position from chunk [{chunk_x}, {chunk_z}]"
        ));
        x = (chunk_x << 4) + (x & 15);
        z = (chunk_z << 4) + (z & 15);
    }
    let pos = [x, y, z];
    let state = chunk.block((x & 15) as usize, y, (z & 15) as usize);
    if !tag.boolean("keepPacked").unwrap_or(false) {
        return load_static(pos, state, tag);
    }
    let promoted = if tag.string("id") == Some(DUMMY) {
        let dummy = state.block_entity_type().map(|kind| BlockEntity::new(kind, pos, state));
        if dummy.is_none() {
            log::warn(&format!(
                "Tried to load a DUMMY block entity @ {} but found not block entity block {} at location",
                block_pos(pos),
                state_name(state)
            ));
        }
        dummy
    } else {
        load_static(pos, state, tag)
    };
    if promoted.is_none() {
        log::warn(&format!("Tried to load a block entity for block {} but failed at location {}", state_name(state), block_pos(pos)));
    }
    promoted
}

fn load_static(pos: Pos, state: BlockState, tag: &Compound) -> Option<BlockEntity> {
    let id = tag.string("id").unwrap_or_default();
    let Some(kind) = identifier::parse(id).as_deref().and_then(type_id) else {
        log::error(&format!("Skipping block entity with invalid type: {}", tag.get("id").map_or_else(|| "null".to_owned(), ToString::to_string)));
        return None;
    };
    if state.block_entity_type() != Some(kind) {
        log::error(&format!(
            "Failed to create block entity {} for block {} at position {} ",
            type_name(kind),
            state_name(state),
            block_pos(pos)
        ));
        return None;
    }
    let mut entity = BlockEntity::new(kind, pos, state);
    entity.load(tag, Loading::FromChunk);
    Some(entity)
}

pub(super) fn block_pos([x, y, z]: Pos) -> String {
    format!("BlockPos{{x={x}, y={y}, z={z}}}")
}

pub(super) fn state_name(state: BlockState) -> String {
    let block = state.block();
    let properties: Vec<String> = block
        .properties()
        .map(|property| {
            let value = state.value(property).expect("a block's states have all its properties");
            format!("{}={}", property.name(), property.values()[value])
        })
        .collect();
    if properties.is_empty() {
        format!("Block{{{}}}", block.name())
    } else {
        format!("Block{{{}}}[{}]", block.name(), properties.join(","))
    }
}

fn keeps_block_entity(state: BlockState, old: BlockState) -> bool {
    KEPT_ACROSS.iter().any(|tag| has_tag(state, tag) && has_tag(old, tag))
}
