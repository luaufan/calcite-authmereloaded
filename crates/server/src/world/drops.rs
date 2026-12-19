use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use calcite_data::{AfterBreakRule, BlockState, Direction, DropsRule, ExperienceRange, entity_type_id, entity_types};
use calcite_loot::{CopyOperation, LootTable, StoredNumber, loot_table};
use calcite_nbt::{Compound, Tag};
use calcite_items::{ItemStack, Patch};
use calcite_loot::{BlockSource, EntityParams, Escaped, ExplorationRequest, FoundMap, LootParams, PackedLoot, SlotItems, roll};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_lighting::LightLayer;
use calcite_world::RandomSequences;

use super::Level;
use super::explorer_maps::Exploring;
use super::sky::LightReader;
use super::block_entities::{BlockEntity, EntityLoot};
use super::blocks::Pos;
use super::interaction::Effect;

const ITEM_ENTITY: &str = "minecraft:item";
const FULL_LIGHT: i32 = 15;
const NO_ITEM: u32 = 0;
const CENTER: f64 = 0.5;
const SCATTER: f64 = 0.25;
const FACE_MOTION: f64 = 0.1;
const SPILL_SPLIT: i32 = 21;
const SPILL_MIN: i32 = 10;
const SPILL_SPREAD: f64 = 0.114_850_001_711_398_36;
const SPAWNER_EXPERIENCE: i32 = 15;
const SPAWNER_EXPERIENCE_SPREAD: i32 = 15;
const SPILL_LIFT: f64 = 0.2;

#[derive(Clone)]
pub struct SharedSequences(Arc<Mutex<RandomSequences>>);

impl SharedSequences {
    pub fn new(sequences: RandomSequences) -> SharedSequences {
        SharedSequences(Arc::new(Mutex::new(sequences)))
    }

    pub fn lock(&self) -> MutexGuard<'_, RandomSequences> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn try_lock(&self) -> Option<MutexGuard<'_, RandomSequences>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

pub enum Motion {
    Popped,
    Dropped,
    Thrown([f64; 3]),
}

pub struct ItemDrop {
    pub position: [f64; 3],
    pub stack: ItemStack,
    pub motion: Motion,
}

#[derive(Default)]
pub struct Drops {
    queued: Vec<(usize, ItemDrop)>,
}


impl BlockSource for Level {
    fn unpacked_slots(&self, packed: &PackedLoot, items: &SlotItems, outer: &mut dyn calcite_loot::LootRandom) -> SlotItems {
        self.unpack_in_roll(packed, items, Some(outer))
    }

    fn loaded_state(&self, pos: [i32; 3]) -> Option<BlockState> {
        Level::is_loaded(self, pos).then(|| self.block(pos))
    }

    fn is_loaded(&self, pos: [i32; 3]) -> bool {
        Level::is_loaded(self, pos)
    }

    fn loaded_biome(&self, pos: [i32; 3]) -> Option<u32> {
        if !self.has_chunk_at(pos) {
            return None;
        }
        self.level_biome(pos)
    }

    fn exploration_map(&self, _request: &ExplorationRequest) -> Option<FoundMap> {
        None
    }

    fn dimension_attribute(&self, attribute: usize) -> calcite_data::EnvValue {
        Level::dimension_attribute(self, attribute)
    }

    fn attribute_at(&self, attribute: usize, pos: [f64; 3]) -> calcite_data::EnvValue {
        self.attribute(attribute, pos)
    }

    fn log_error(&self, message: &str) {
        crate::log::error(message);
    }

    fn log_warn(&self, message: &str) {
        crate::log::warn(message);
    }

    fn weather(&self) -> (bool, bool) {
        (self.weather.is_raining(), self.is_thundering())
    }

    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        self.loot.scores.score(holder, objective)
    }

    fn stored_number(&self, access: &StoredNumber) -> Option<Tag> {
        self.loot.storage.number(access)
    }

    fn clock_ticks(&self, clock: u32) -> Option<i64> {
        self.loot.clocks.total_ticks(clock as usize)
    }

    fn storage(&self, id: &str) -> Tag {
        self.loot.storage.tag(id)
    }

    fn copy_custom_data(&self, operations: &[CopyOperation], source: &Tag, target: Option<&Compound>) -> Option<Compound> {
        crate::game::copy_custom_data(operations, source, target)
    }

    fn dimension(&self) -> &str {
        &self.name
    }

    fn structure_piece_at(&self, pos: [i32; 3], structures: &[u16]) -> bool {
        self.has_structure_piece_among(pos, structures)
    }

    fn smokey(&self, pos: [i32; 3]) -> bool {
        self.is_smokey(pos)
    }

    fn max_local_raw_brightness(&self, pos: [i32; 3]) -> i32 {
        LightReader::max_local_raw_brightness(self, pos)
    }

    fn can_see_sky(&self, pos: [i32; 3]) -> bool {
        self.brightness(LightLayer::Sky, pos) >= FULL_LIGHT
    }

    fn block_entity_data(&self, pos: [i32; 3]) -> Option<Compound> {
        self.block_entity(pos).map(BlockEntity::save_with_full_metadata)
    }

    fn block_entity_components(&self, pos: [i32; 3]) -> Option<Vec<(u16, calcite_items::Value)>> {
        self.block_entity(pos).map(BlockEntity::collect_components)
    }

    fn team(&self, holder: &str) -> Option<String> {
        self.loot.scores.team(holder)
    }
}

pub fn center([x, y, z]: Pos) -> [f64; 3] {
    [f64::from(x) + CENTER, f64::from(y) + CENTER, f64::from(z) + CENTER]
}

pub(in crate::world) fn item_size() -> (f64, f64) {
    let kind = entity_type_id(ITEM_ENTITY).expect("vanilla has item entities");
    let definition = &entity_types()[kind];
    (f64::from(definition.width), f64::from(definition.height))
}

pub fn sample_experience(range: ExperienceRange, random: &mut LegacyRandom) -> i32 {
    match range {
        ExperienceRange::Constant(value) => value,
        ExperienceRange::Uniform(min, max) => RandomSource::next_int_bounded(random, max - min + 1) + min,
    }
}

pub fn after_break_experience(rule: AfterBreakRule, random: &mut LegacyRandom) -> i32 {
    match rule {
        AfterBreakRule::Experience(range) => sample_experience(range, random),
        AfterBreakRule::Spawner => spawner_experience(random),
        AfterBreakRule::Infestation | AfterBreakRule::Nothing => 0,
    }
}

pub fn spawner_experience(random: &mut LegacyRandom) -> i32 {
    SPAWNER_EXPERIENCE + random.next_int_bounded(SPAWNER_EXPERIENCE_SPREAD) + random.next_int_bounded(SPAWNER_EXPERIENCE_SPREAD)
}

fn next_double_between(random: &mut LegacyRandom, min: f64, max: f64) -> f64 {
    if min >= max { min } else { random.next_double() * (max - min) + min }
}

pub struct LootSite {
    pub origin: [f64; 3],
    pub entity: Option<EntityParams>,
    pub block: Option<(BlockState, Option<EntityLoot>)>,
}

#[derive(Clone, Copy)]
pub enum LootBreaker<'a> {
    Nobody,
    Unseen,
    Known(&'a EntityParams),
}

impl Level {
    pub fn drop_resources(&mut self, state: BlockState, pos: Pos) {
        self.drop_resources_by(state, pos, LootBreaker::Nobody);
    }

    pub fn drop_resources_by(&mut self, state: BlockState, pos: Pos, breaker: LootBreaker<'_>) {
        let tool = ItemStack::new(NO_ITEM, 0, Patch::default());
        let block_entity = self.block_entity(pos).map(BlockEntity::loot);
        self.drop_block_loot(state, pos, &tool, breaker, block_entity.as_ref());
        let rule = state.block().after_break_rule();
        if rule == AfterBreakRule::Infestation {
            self.queue_effect(Effect::Infest(pos));
        }
        let experience = after_break_experience(rule, &mut self.random);
        if experience > 0 {
            self.queue_effect(Effect::BlockExperience(pos, experience));
        }
    }

    pub fn drop_block_loot(&mut self, state: BlockState, pos: Pos, tool: &ItemStack, breaker: LootBreaker<'_>, block_entity: Option<&EntityLoot>) {
        for stack in crate::uncaught::uncaught(self.block_loot(state, pos, tool, breaker, block_entity)) {
            self.pop_resource(pos, stack);
        }
    }

    pub fn block_loot(&mut self, state: BlockState, pos: Pos, tool: &ItemStack, breaker: LootBreaker<'_>, block_entity: Option<&EntityLoot>) -> Result<Vec<ItemStack>, Escaped> {
        let state = self.dropped_state(state, pos);
        match calcite_loot::block_loot_table(state.block()) {
            Some(table) => self.roll_loot(&table, (state, pos), tool, breaker, block_entity),
            None => Ok(Vec::new()),
        }
    }

    pub fn block_loot_at(&mut self, state: BlockState, origin: [f64; 3], tool: &ItemStack, breaker: LootBreaker<'_>) -> Vec<ItemStack> {
        let state = self.dropped_state(state, origin.map(|axis| axis.floor() as i32));
        match calcite_loot::block_loot_table(state.block()) {
            Some(table) => crate::uncaught::uncaught(self.roll_with(&table, (state, origin), tool, breaker, None, None)),
            None => Vec::new(),
        }
    }

    pub(in crate::world) fn interact_loot(&mut self, table: &str, state: BlockState, pos: Pos, tool: &ItemStack) -> Vec<ItemStack> {
        let table = loot_table(table).expect("the built-in datapack has every interaction loot table");
        let block_entity = self.block_entity(pos).map(BlockEntity::loot);
        crate::uncaught::uncaught(self.roll_loot(&table, (state, pos), tool, LootBreaker::Nobody, block_entity.as_ref()))
    }

    pub fn explosion_loot(&mut self, state: BlockState, pos: Pos, breaker: LootBreaker<'_>, radius: Option<f32>) -> Vec<ItemStack> {
        let state = self.dropped_state(state, pos);
        let Some(table) = calcite_loot::block_loot_table(state.block()) else {
            return Vec::new();
        };
        let tool = ItemStack::new(NO_ITEM, 0, Patch::default());
        let block_entity = self.block_entity(pos).map(BlockEntity::loot);
        crate::uncaught::uncaught(self.roll_with(&table, (state, center(pos)), &tool, breaker, block_entity.as_ref(), radius))
    }

    fn dropped_state(&self, state: BlockState, pos: Pos) -> BlockState {
        match state.block().drops_rule() {
            DropsRule::MovedBlock => self.moved_state(pos).unwrap_or(BlockState::AIR),
            _ => state,
        }
    }

    pub fn roll_loot(
        &mut self,
        table: &LootTable,
        place: (BlockState, Pos),
        tool: &ItemStack,
        breaker: LootBreaker<'_>,
        block_entity: Option<&EntityLoot>,
    ) -> Result<Vec<ItemStack>, Escaped> {
        self.roll_with(table, (place.0, center(place.1)), tool, breaker, block_entity, None)
    }

    fn roll_with(
        &mut self,
        table: &LootTable,
        (state, origin): (BlockState, [f64; 3]),
        tool: &ItemStack,
        breaker: LootBreaker<'_>,
        block_entity: Option<&EntityLoot>,
        explosion_radius: Option<f32>,
    ) -> Result<Vec<ItemStack>, Escaped> {
        let mut random = self.random.clone();
        let sequences = self.sequences.clone();
        let world_seed = self.world_seed;
        let drops = {
            let exploring = Exploring::new(self);
            let params = LootParams {
                state: Some(state),
                origin,
                tool: Some(tool),
                breaker: !matches!(breaker, LootBreaker::Nobody),
                block_entity: block_entity.map(|loot| &loot.facts),
                explosion_radius,
                entity: match breaker {
                    LootBreaker::Known(params) => Some(params),
                    LootBreaker::Nobody | LootBreaker::Unseen => None,
                },
                level: &exploring,
                dynamic: block_entity.map_or(&[][..], |loot| &loot.dynamic[..]),
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            match &table.random_sequence {
                Some(sequence) => roll(table, &params, &mut sequences.lock().get(sequence, world_seed)),
                None => roll(table, &params, &mut random),
            }
        };
        if table.random_sequence.is_none() {
            self.random = random;
        }
        self.settle_unpacks();
        drops
    }

    pub fn compute<T>(&mut self, site: &LootSite, evaluate: impl FnOnce(&LootParams<'_>, &mut LegacyRandom) -> T) -> T {
        let mut random = self.random.clone();
        let computed = {
            let exploring = Exploring::new(self);
            let params = LootParams {
                state: site.block.as_ref().map(|(state, _)| *state),
                origin: site.origin,
                tool: None,
                breaker: false,
                block_entity: site.block.as_ref().and_then(|(_, block_entity)| block_entity.as_ref()).map(|loot| &loot.facts),
                explosion_radius: None,
                entity: site.entity.as_ref(),
                level: &exploring,
                dynamic: &[],
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            evaluate(&params, &mut random)
        };
        self.random = random;
        computed
    }

    pub fn pop_resource(&mut self, pos: Pos, stack: ItemStack) {
        let position = self.pop_position(pos);
        self.queue_drop(ItemDrop { position, stack, motion: Motion::Popped });
    }

    pub fn pop_position(&mut self, pos: Pos) -> [f64; 3] {
        let half_height = item_size().1 / 2.0;
        let [x, y, z] = center(pos);
        let x = x + next_double_between(&mut self.random, -SCATTER, SCATTER);
        let y = y + next_double_between(&mut self.random, -SCATTER, SCATTER) - half_height;
        let z = z + next_double_between(&mut self.random, -SCATTER, SCATTER);
        [x, y, z]
    }

    pub fn pop_from_face(&mut self, pos: Pos, face: Direction) -> ([f64; 3], [f64; 3]) {
        let (width, height) = item_size();
        let (half_width, half_height) = (width / 2.0, height / 2.0);
        let random = &mut self.random;
        let step = face.offset().map(f64::from);
        let [x, y, z] = center(pos);
        let mut along = |axis: usize, half: f64| {
            if step[axis] == 0.0 { next_double_between(random, -SCATTER, SCATTER) } else { step[axis] * (CENTER + half) }
        };
        let position = [x + along(0, half_width), y + along(1, half_height) - half_height, z + along(2, half_width)];
        let mut motion = |axis: usize, min: f64, lift: f64| {
            if step[axis] == 0.0 { next_double_between(random, min, FACE_MOTION) } else { step[axis] * FACE_MOTION + lift }
        };
        let delta = [motion(0, -FACE_MOTION, 0.0), motion(1, 0.0, FACE_MOTION), motion(2, -FACE_MOTION, 0.0)];
        (position, delta)
    }

    pub(in crate::world) fn throw_item(&mut self, position: [f64; 3], delta: [f64; 3], stack: ItemStack) {
        self.queue_drop(ItemDrop { position, stack, motion: Motion::Thrown(delta) });
    }

    pub(in crate::world) fn drop_item(&mut self, position: [f64; 3], stack: ItemStack) {
        self.queue_drop(ItemDrop { position, stack, motion: Motion::Dropped });
    }

    pub(in crate::world) fn spill(&mut self, [x, y, z]: Pos, stack: ItemStack) {
        self.spill_at([x, y, z].map(f64::from), stack);
    }

    pub fn spill_at(&mut self, [x, y, z]: [f64; 3], mut stack: ItemStack) {
        let kind = entity_type_id(ITEM_ENTITY).expect("vanilla has item entities");
        let size = f64::from(entity_types()[kind].width);
        let (range, half) = (1.0 - size, size / 2.0);
        let position = [
            x.floor() + self.random.next_double() * range + half,
            y.floor() + self.random.next_double() * range,
            z.floor() + self.random.next_double() * range + half,
        ];
        while !stack.is_empty() {
            let part = stack.split(RandomSource::next_int_bounded(&mut self.random, SPILL_SPLIT) + SPILL_MIN);
            let delta = [
                self.random.triangle(0.0, SPILL_SPREAD),
                self.random.triangle(SPILL_LIFT, SPILL_SPREAD),
                self.random.triangle(0.0, SPILL_SPREAD),
            ];
            self.throw_item(position, delta, part);
        }
    }

    fn queue_drop(&mut self, drop: ItemDrop) {
        let after = self.blocks.effect_count();
        self.drops.queued.push((after, drop));
    }

    pub fn has_drops(&self) -> bool {
        !self.drops.queued.is_empty()
    }

    pub fn take_drops(&mut self) -> Vec<ItemDrop> {
        if self.drops.queued.is_empty() {
            return Vec::new();
        }
        mem::take(&mut self.drops.queued).into_iter().map(|(_, drop)| drop).collect()
    }

    pub(in crate::world) fn has_reaching_effects(&self) -> bool {
        self.blocks.has_reaching_effects() || !self.drops.queued.is_empty()
    }

    pub fn release(&mut self) -> Vec<Effect> {
        let mut drops = mem::take(&mut self.drops.queued).into_iter().peekable();
        let mut released = Vec::new();
        for (index, effect) in self.blocks.take_effects().into_iter().enumerate() {
            while let Some((_, drop)) = drops.next_if(|(after, _)| *after <= index) {
                released.push(Effect::Drop(drop));
            }
            released.push(effect);
        }
        released.extend(drops.map(|(_, drop)| Effect::Drop(drop)));
        released.extend(self.take_posted().into_iter().map(Effect::Posted));
        released
    }
}
