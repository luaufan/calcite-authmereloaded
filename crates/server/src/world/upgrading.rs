use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::{Arc, LazyLock};

use serde::Deserialize;
use calcite_data::{Block, BlockState, Direction, FluidType, identifier, registry};
use calcite_items::ItemStack;
use calcite_world::{NeighborTick, Side, UpgradeData};

use super::blocks::{Pos, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE, UPDATE_LIMIT};
use super::interaction::{value, with};
use super::{Level, Slot};

const BUILT_IN: &str = include_str!("../../data/upgrade.toml");
const UPGRADE_FLAGS: u32 = UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE;
const TYPE: &str = "type";
const FACING: &str = "facing";
const AGE: &str = "age";
const SINGLE: &str = "single";
const LEFT: &str = "left";
const RIGHT: &str = "right";
const GROWN: &str = "7";
const AIR: &str = "minecraft:air";
const EMPTY: &str = "minecraft:empty";
const FLUIDS: &str = "minecraft:fluid";

#[derive(Deserialize)]
struct File {
    kept: Vec<String>,
    chests: Vec<String>,
    stems: Vec<StemFile>,
}

#[derive(Deserialize)]
struct StemFile {
    stem: String,
    fruit: String,
    attached: String,
}

struct Fixers {
    kept: HashSet<Block>,
    chests: HashSet<Block>,
    stems: HashMap<Block, (Block, Block)>,
}

static FIXERS: LazyLock<Fixers> = LazyLock::new(|| parse(BUILT_IN).expect("the built-in upgrade fixers are checked at startup"));

pub fn check_upgrade_fixers() -> Result<(), String> {
    parse(BUILT_IN).map(|_| ()).map_err(|error| format!("data/upgrade.toml: {error}"))
}

fn parse(text: &str) -> Result<Fixers, String> {
    let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
    let block = |name: &str| Block::from_name(name).ok_or_else(|| format!("unknown block {name}"));
    let blocks = |names: &[String]| names.iter().map(|name| block(name)).collect::<Result<HashSet<_>, _>>();
    let stems = file
        .stems
        .iter()
        .map(|stem| Ok((block(&stem.stem)?, (block(&stem.fruit)?, block(&stem.attached)?))))
        .collect::<Result<_, String>>()?;
    Ok(Fixers { kept: blocks(&file.kept)?, chests: blocks(&file.chests)?, stems })
}

impl Level {
    pub(in crate::world) fn upgrade_chunk(&mut self, pos: (i32, i32)) {
        let Some(Slot { chunk, .. }) = self.chunks.get_mut(&pos) else {
            return;
        };
        if chunk.kept.upgrade_data.is_none() {
            return;
        }
        let Some(mut data) = Arc::make_mut(chunk).kept.upgrade_data.take() else {
            return;
        };
        self.upgrade_inside(&mut data, pos);
        for side in Side::ALL {
            if data.remove_side(side) {
                self.upgrade_side(pos, side);
            }
        }
        for tick in &data.block_ticks {
            self.schedule_neighbor_block_tick(tick);
        }
        for tick in &data.fluid_ticks {
            self.schedule_neighbor_fluid_tick(tick);
        }
    }

    fn upgrade_inside(&mut self, data: &mut UpgradeData, (x, z): (i32, i32)) {
        let min_section = self.min_y() >> 4;
        for (index, coordinates) in mem::take(&mut data.indices).into_iter().enumerate() {
            let section_y = (min_section + index as i32) << 4;
            for coordinate in coordinates.unwrap_or_default() {
                let pos = [(x << 4) + (coordinate & 15), section_y + (coordinate >> 8 & 15), (z << 4) + (coordinate >> 4 & 15)];
                self.upgrade_block(pos);
            }
        }
    }

    fn upgrade_side(&mut self, (x, z): (i32, i32), side: Side) {
        let [min_x, max_x, min_z, max_z] = side_columns(side);
        for block_z in min_z..=max_z {
            for y in self.min_y()..=self.max_y() {
                for block_x in min_x..=max_x {
                    self.upgrade_block([(x << 4) + block_x, y, (z << 4) + block_z]);
                }
            }
        }
    }

    fn upgrade_block(&mut self, pos: Pos) {
        let state = self.block(pos);
        let mut upgraded = state;
        for direction in Direction::ALL {
            upgraded = self.fix_block(upgraded, pos, direction);
        }
        self.update_or_destroy(state, upgraded, pos, UPGRADE_FLAGS, UPDATE_LIMIT);
    }

    fn fix_block(&mut self, state: BlockState, pos: Pos, direction: Direction) -> BlockState {
        let fixers = &*FIXERS;
        let block = state.block();
        let beside = direction.relative(pos);
        let neighbour = self.block(beside);
        if fixers.kept.contains(&block) {
            state
        } else if fixers.chests.contains(&block) {
            self.join_chests(state, pos, direction, beside, neighbour)
        } else if let Some(&(fruit, attached)) = fixers.stems.get(&block) {
            attach_stem(state, direction, neighbour, fruit, attached)
        } else {
            self.update_shape_ticking(state, pos, direction, neighbour)
        }
    }

    fn join_chests(&mut self, state: BlockState, pos: Pos, direction: Direction, beside: Pos, neighbour: BlockState) -> BlockState {
        let single = |state: BlockState| value(state, TYPE) == Some(SINGLE);
        if neighbour.block() != state.block() || direction.axis() == 1 || !single(state) || !single(neighbour) {
            return state;
        }
        let Some(facing) = value(state, FACING).and_then(Direction::from_name) else {
            return state;
        };
        if direction.axis() == facing.axis() || value(neighbour, FACING) != Some(facing.name()) {
            return state;
        }
        let (joined, other) = if direction == facing.clockwise() { (LEFT, RIGHT) } else { (RIGHT, LEFT) };
        self.set_block(beside, with(neighbour, TYPE, other), UPGRADE_FLAGS);
        if matches!(facing, Direction::North | Direction::East) {
            self.swap_chest_items(pos, beside);
        }
        with(state, TYPE, joined)
    }

    fn swap_chest_items(&mut self, one: Pos, two: Pos) {
        let has_items = |level: &mut Level, pos: Pos| level.block_entity_mut(pos).and_then(|entity| entity.container_mut()).is_some();
        if !has_items(self, one) || !has_items(self, two) {
            return;
        }
        let first = self.chest_items(one, Vec::new());
        let second = self.chest_items(two, first);
        self.chest_items(one, second);
    }

    fn chest_items(&mut self, pos: Pos, items: Vec<Option<ItemStack>>) -> Vec<Option<ItemStack>> {
        self.block_entity_mut(pos)
            .and_then(|entity| entity.container_mut())
            .map(|container| mem::replace(&mut container.items, items))
            .unwrap_or_default()
    }

    fn schedule_neighbor_block_tick(&mut self, tick: &NeighborTick) {
        let named = identifier::parse(&tick.kind).and_then(|name| Block::from_name(&name)).filter(|block| block.name() != AIR);
        let block = named.unwrap_or_else(|| self.block(tick.pos).block());
        self.schedule_tick_with(tick.pos, block, tick.delay, tick.priority);
    }

    fn schedule_neighbor_fluid_tick(&mut self, tick: &NeighborTick) {
        let named = identifier::parse(&tick.kind).filter(|name| name != EMPTY).and_then(|name| fluid_named(&name));
        let fluid = named.unwrap_or_else(|| self.block(tick.pos).fluid_state().kind());
        self.schedule_fluid_tick_with(tick.pos, fluid, tick.delay, tick.priority);
    }
}

fn fluid_named(name: &str) -> Option<FluidType> {
    let id = registry(FLUIDS)?.id_of(name)?;
    FluidType::from_id(u32::try_from(id).ok()?)
}

fn attach_stem(state: BlockState, direction: Direction, neighbour: BlockState, fruit: Block, attached: Block) -> BlockState {
    if value(state, AGE) != Some(GROWN) || neighbour.block() != fruit {
        return state;
    }
    with(attached.default_state(), FACING, direction.name())
}

fn side_columns(side: Side) -> [i32; 4] {
    let (north, east, south, west) = match side {
        Side::North => (true, false, false, false),
        Side::NorthEast => (true, true, false, false),
        Side::East => (false, true, false, false),
        Side::SouthEast => (false, true, true, false),
        Side::South => (false, false, true, false),
        Side::SouthWest => (false, false, true, true),
        Side::West => (false, false, false, true),
        Side::NorthWest => (true, false, false, true),
    };
    let singular = [north, east, south, west].iter().filter(|&&set| set).count() == 1;
    let edge = |low: bool| if low { 0 } else { 15 };
    let (min_x, max_x) = if !singular || !north && !south { (edge(west), edge(west)) } else { (1, 14) };
    let (min_z, max_z) = if !singular || !east && !west { (edge(north), edge(north)) } else { (1, 14) };
    [min_x, max_x, min_z, max_z]
}
