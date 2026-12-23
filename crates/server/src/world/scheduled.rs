
use calcite_data::game_rule_ids::{LAVA_SOURCE_CONVERSION, WATER_SOURCE_CONVERSION};
use calcite_data::{Block, FluidType, identifier, registry};
use calcite_nbt::{Compound, Tag};
use calcite_world::{PlannedTick, PlannedTicks};

use super::blocks::Pos;
use super::plates::senses_occupants;
use super::ticks::{ChunkTicks, LevelTicks, MAX_TICKS_PER_TICK, SavedTick, ScheduledTick, chunk_key, unpack_key};
use super::{CommandOutcome, CommandRequest, Level, World};
use crate::log;

const FLUIDS: &str = "minecraft:fluid";
pub const EXTREMELY_HIGH: i32 = -3;
pub const VERY_HIGH: i32 = -2;
pub const HIGH: i32 = -1;
pub const NORMAL: i32 = 0;
const EXTREMELY_LOW: i32 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::world) enum TickKind {
    Blocks,
    Fluids,
}

pub enum BlockTickPause {
    Command(CommandRequest),
    Occupants,
    Effects,
}

#[derive(Default)]
pub struct Scheduled {
    blocks: LevelTicks,
    fluids: LevelTicks,
    sub_ticks: i64,
    game_time: i64,
}

pub struct PackedTicks {
    blocks: Vec<SavedTick>,
    fluids: Vec<SavedTick>,
}

impl Level {
    pub fn schedule_tick(&mut self, pos: Pos, block: Block, delay: i32) {
        self.schedule_tick_with(pos, block, delay, NORMAL);
    }

    pub fn clear_block_ticks_in(&mut self, min: Pos, max: Pos) {
        self.scheduled.blocks.clear_area(min, max);
    }

    pub fn game_time(&self) -> i64 {
        self.scheduled.game_time
    }

    pub fn has_scheduled_tick(&self, pos: Pos, block: Block) -> bool {
        self.scheduled.blocks.has_scheduled(u32::from(block.id()), pos)
    }

    pub fn will_tick_this_tick(&mut self, pos: Pos, block: Block) -> bool {
        self.scheduled.blocks.will_tick_this_tick(u32::from(block.id()), pos)
    }

    pub fn schedule_tick_with(&mut self, pos: Pos, block: Block, delay: i32, priority: i32) {
        self.scheduled.schedule(TickKind::Blocks, u32::from(block.id()), pos, delay, priority);
    }

    pub fn schedule_fluid_tick(&mut self, pos: Pos, fluid: FluidType, delay: i32) {
        self.schedule_fluid_tick_with(pos, fluid, delay, NORMAL);
    }

    pub fn schedule_fluid_tick_with(&mut self, pos: Pos, fluid: FluidType, delay: i32, priority: i32) {
        self.scheduled.schedule(TickKind::Fluids, fluid.id(), pos, delay, priority);
    }

    pub fn block_ticks_in(&self, min: Pos, max: Pos) -> Vec<ScheduledTick> {
        self.scheduled.blocks.area_ticks(min, max)
    }

    pub fn schedule_copied_ticks(&mut self, ticks: Vec<ScheduledTick>, offset: Pos) {
        self.scheduled.blocks.schedule_copies(ticks, offset);
    }

    pub(in crate::world) fn add_tick_containers(&mut self, (x, z): (i32, i32), [blocks, fluids]: [Option<Tag>; 2]) {
        let key = chunk_key(x, z);
        let blocks = saved_ticks(blocks, key, |name| Block::from_name(name).map(|block| u32::from(block.id())));
        let fluids = saved_ticks(fluids, key, fluid_id);
        self.add_saved_ticks((x, z), blocks, fluids);
    }

    pub(in crate::world) fn add_planned_ticks(&mut self, (x, z): (i32, i32), planned: PlannedTicks) {
        let key = chunk_key(x, z);
        self.add_saved_ticks((x, z), placed_ticks(planned.blocks, key), placed_ticks(planned.fluids, key));
    }

    fn add_saved_ticks(&mut self, (x, z): (i32, i32), blocks: Vec<SavedTick>, fluids: Vec<SavedTick>) {
        self.scheduled.blocks.add_chunk(x, z, ChunkTicks::from_saved(blocks));
        self.scheduled.fluids.add_chunk(x, z, ChunkTicks::from_saved(fluids));
    }

    pub(in crate::world) fn start_ticking_chunk(&mut self, (x, z): (i32, i32), game_time: i64) {
        self.scheduled.blocks.unpack_chunk(x, z, game_time);
        self.scheduled.fluids.unpack_chunk(x, z, game_time);
    }

    pub(in crate::world) fn remove_tick_containers(&mut self, (x, z): (i32, i32)) {
        self.scheduled.blocks.remove_chunk(x, z);
        self.scheduled.fluids.remove_chunk(x, z);
    }

    pub(in crate::world) fn packed_ticks(&self, (x, z): (i32, i32)) -> PackedTicks {
        let time = self.scheduled.game_time;
        let pack = |ticks: &LevelTicks| ticks.chunk(x, z).map(|chunk| chunk.pack(time)).unwrap_or_default();
        PackedTicks { blocks: pack(&self.scheduled.blocks), fluids: pack(&self.scheduled.fluids) }
    }

    pub(in crate::world) fn tick_scheduled(
        &mut self,
        kind: TickKind,
        game_time: i64,
        can_tick: impl Fn(&Level, i32, i32) -> bool,
        entities_loaded: impl Fn(i32, i32) -> bool,
    ) -> bool {
        self.scheduled.game_time = game_time;
        let mut ticks = std::mem::take(self.scheduled.ticks(kind));
        ticks.collect(game_time, MAX_TICKS_PER_TICK, |key| {
            let (x, z) = unpack_key(key);
            can_tick(self, x, z) && entities_loaded(x, z)
        });
        *self.scheduled.ticks(kind) = ticks;
        self.drain_scheduled(kind)
    }

    pub(in crate::world) fn drain_scheduled(&mut self, kind: TickKind) -> bool {
        loop {
            if kind == TickKind::Blocks && self.awaits_occupants() {
                return false;
            }
            let Some(tick) = self.scheduled.ticks(kind).next() else {
                break;
            };
            match kind {
                TickKind::Blocks => {
                    let state = self.block(tick.pos);
                    if u32::from(state.block().id()) == tick.kind {
                        self.tick_block(state, tick.pos);
                    }
                    if self.command_tick_paused() || self.has_reaching_effects() {
                        return false;
                    }
                }
                TickKind::Fluids => {
                    if let Some(fluid) = FluidType::from_id(tick.kind) {
                        self.tick_fluid(tick.pos, fluid);
                    }
                }
            }
        }
        self.scheduled.ticks(kind).finish();
        true
    }

    fn awaits_occupants(&self) -> bool {
        self.occupants.is_uncounted()
            && self.scheduled.blocks.upcoming().and_then(|tick| u16::try_from(tick.kind).ok()).and_then(Block::from_id).is_some_and(senses_occupants)
    }

    fn block_tick_pause(&mut self, finished: bool) -> Option<BlockTickPause> {
        match self.take_command_request() {
            Some(request) => Some(BlockTickPause::Command(request)),
            None if !finished && !self.has_reaching_effects() && self.awaits_occupants() => Some(BlockTickPause::Occupants),
            None if !finished => Some(BlockTickPause::Effects),
            None => None,
        }
    }

    fn is_position_ticking(&self, x: i32, z: i32) -> bool {
        self.chunk_map.in_block_ticking_range((x, z)) && self.chunk_map.is_ticking((x, z))
    }
}

impl World {
    pub fn tick_block_ticks(&mut self, level: usize, entities_loaded: &crate::world::pos_hash::PosSet<(i32, i32)>) -> Option<BlockTickPause> {
        let game_time = self.data.game_time;
        let loaded = |x, z| entities_loaded.contains(&(x, z));
        let level = &mut self.levels[level];
        let finished = level.tick_scheduled(TickKind::Blocks, game_time, |level, x, z| level.is_position_ticking(x, z), loaded);
        level.block_tick_pause(finished)
    }

    pub fn block_ticks_may_run(&self, level: usize) -> bool {
        self.levels[level].scheduled.blocks.may_run(self.data.game_time)
    }

    pub fn resume_block_ticks(&mut self, level: usize, outcome: Option<CommandOutcome>) -> Option<BlockTickPause> {
        let level = &mut self.levels[level];
        if let Some(outcome) = outcome {
            level.command_finished(outcome);
        }
        let finished = !level.command_tick_paused() && level.drain_scheduled(TickKind::Blocks);
        level.block_tick_pause(finished)
    }

    pub fn tick_fluid_ticks(&mut self, level: usize, entities_loaded: &crate::world::pos_hash::PosSet<(i32, i32)>) {
        let game_time = self.data.game_time;
        let (water, lava) = (self.rules.boolean(WATER_SOURCE_CONVERSION), self.rules.boolean(LAVA_SOURCE_CONVERSION));
        let level = &mut self.levels[level];
        level.set_source_conversion(water, lava);
        let loaded = |x, z| entities_loaded.contains(&(x, z));
        level.tick_scheduled(TickKind::Fluids, game_time, |level, x, z| level.is_position_ticking(x, z), loaded);
    }

    pub fn sync_game_time(&mut self) {
        let game_time = self.data.game_time;
        for level in &mut self.levels {
            level.scheduled.game_time = game_time;
        }
    }
}

impl Scheduled {
    fn ticks(&mut self, kind: TickKind) -> &mut LevelTicks {
        match kind {
            TickKind::Blocks => &mut self.blocks,
            TickKind::Fluids => &mut self.fluids,
        }
    }

    fn schedule(&mut self, kind: TickKind, id: u32, pos: Pos, delay: i32, priority: i32) {
        let tick = ScheduledTick {
            kind: id,
            pos,
            trigger: self.game_time + i64::from(delay),
            priority,
            sub_tick: self.sub_ticks,
        };
        self.sub_ticks += 1;
        let ticks = self.ticks(kind);
        if ticks.chunk(pos[0] >> 4, pos[2] >> 4).is_none() {
            let [x, y, z] = pos;
            log::error(&format!("Trying to schedule tick in not loaded position BlockPos{{x={x}, y={y}, z={z}}}"));
            return;
        }
        ticks.schedule(tick);
    }
}

fn fluid_id(name: &str) -> Option<u32> {
    registry(FLUIDS)?.id_of(name).map(|id| id as u32)
}

fn placed_ticks(planned: Vec<PlannedTick>, chunk: i64) -> Vec<SavedTick> {
    planned
        .into_iter()
        .map(|tick| SavedTick { kind: tick.kind, pos: tick.position, delay: tick.delay, priority: tick.priority.clamp(EXTREMELY_HIGH, EXTREMELY_LOW) })
        .filter(|tick| in_chunk(tick, chunk))
        .collect()
}

fn in_chunk(tick: &SavedTick, chunk: i64) -> bool {
    chunk_key(tick.pos[0] >> 4, tick.pos[2] >> 4) == chunk
}

fn saved_ticks(list: Option<Tag>, chunk: i64, kind: impl Fn(&str) -> Option<u32>) -> Vec<SavedTick> {
    let Some(Tag::List(entries)) = list else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let Tag::Compound(entry) = entry else {
                return None;
            };
            let int = |key: &str| entry.get(key).and_then(Tag::int_value);
            let name = identifier::parse(entry.string("i")?)?;
            Some(SavedTick {
                kind: kind(&name)?,
                pos: [int("x")?, int("y")?, int("z")?],
                delay: int("t")?,
                priority: int("p")?.clamp(EXTREMELY_HIGH, EXTREMELY_LOW),
            })
        })
        .filter(|tick| in_chunk(tick, chunk))
        .collect()
}

impl PackedTicks {
    pub(in crate::world) fn encoded(self) -> (Vec<Compound>, Vec<Compound>) {
        let block_name = |id: u32| {
            u16::try_from(id)
                .ok()
                .and_then(Block::from_id)
                .map_or_else(String::new, |block| block.name().to_owned())
        };
        let fluid_name = |id: u32| {
            registry(FLUIDS)
                .and_then(|fluids| fluids.name_of(id as usize))
                .unwrap_or_default()
                .to_owned()
        };
        let encoded = |ticks: Vec<SavedTick>, name: &dyn Fn(u32) -> String| ticks.into_iter().map(|tick| encode(tick, name)).collect();
        (encoded(self.blocks, &block_name), encoded(self.fluids, &fluid_name))
    }
}

fn encode(tick: SavedTick, name: &dyn Fn(u32) -> String) -> Compound {
    let [x, y, z] = tick.pos;
    let mut tag = Compound::new();
    tag.insert("i".to_owned(), Tag::String(name(tick.kind)));
    tag.insert("x".to_owned(), Tag::Int(x));
    tag.insert("y".to_owned(), Tag::Int(y));
    tag.insert("z".to_owned(), Tag::Int(z));
    tag.insert("t".to_owned(), Tag::Int(tick.delay));
    tag.insert("p".to_owned(), Tag::Int(tick.priority));
    tag.into_java_order()
}
