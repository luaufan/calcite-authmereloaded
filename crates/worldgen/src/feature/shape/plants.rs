use calcite_data::{Block, BlockState, Direction};

use super::{ShapeClass, ShapeLevel, Update};
use crate::feature::blocks::{above, below, flag, leaf_distance, property, with, with_flag};
use crate::feature::kinds::mossy_carpet;
use crate::feature::level::LevelReader;
use crate::feature::survive::{attaches_to, can_attach_to, has_any_face};

const VINE_SIDES: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

fn air() -> Option<BlockState> {
    Some(BlockState::AIR)
}

fn facing(state: BlockState) -> Option<Direction> {
    property(state, "facing").and_then(Direction::from_name)
}

pub(super) fn update_shape<L: ShapeLevel + ?Sized>(
    update: &Update,
    level: &mut L,
    class: ShapeClass,
    state: BlockState,
) -> Option<BlockState> {
    let position = update.position;
    let direction = update.direction;
    let neighbor = update.neighbor;
    match class {
        ShapeClass::Leaves => {
            update.waterlogged_tick(level, state);
            let distance = leaf_distance(neighbor).unwrap_or(7) + 1;
            if property(state, "distance").and_then(|own| own.parse().ok()) != Some(distance) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            Some(state)
        }
        ShapeClass::Farmland => {
            if direction == Direction::Up && !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            None
        }
        ShapeClass::Survives => (!update.survives(level, state)).then_some(BlockState::AIR),
        ShapeClass::DoublePlant => {
            let lower = property(state, "half") == Some("lower");
            let other_half = neighbor.block() == state.block() && property(neighbor, "half") != property(state, "half");
            if !direction.is_horizontal() && lower == (direction == Direction::Up) && !other_half {
                return air();
            }
            if lower && direction == Direction::Down && !update.survives(level, state) { air() } else { None }
        }
        ShapeClass::Vine => {
            if direction == Direction::Down {
                return None;
            }
            let updated = vine_state(state, level, position);
            Some(if has_vine_faces(updated) { updated } else { BlockState::AIR })
        }
        ShapeClass::Cocoa if Some(direction) == facing(state) && !update.survives(level, state) => air(),
        ShapeClass::ShelfMushroom if Some(direction.opposite()) == facing(state) && !update.survives(level, state) => air(),
        ShapeClass::SporeBlossom if direction == Direction::Up && !update.survives(level, state) => air(),
        ShapeClass::Cocoa | ShapeClass::ShelfMushroom | ShapeClass::SporeBlossom => None,
        ShapeClass::TickUnlessSurvives => {
            if !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            None
        }
        ShapeClass::HangingRoots if direction == Direction::Up && !update.survives(level, state) => air(),
        ShapeClass::HangingRoots => {
            update.waterlogged_tick(level, state);
            None
        }
        ShapeClass::MangrovePropagule => {
            update.waterlogged_tick(level, state);
            if direction == Direction::Up && !update.survives(level, state) { air() } else { None }
        }
        ShapeClass::HangingMoss => {
            if !can_attach_to(level, Direction::Up, position) && level.block(above(position)).block() != state.block() {
                level.schedule_block_tick(position, state.block(), 1);
            }
            Some(with_flag(state, "tip", level.block(below(position)).block() != state.block()))
        }
        ShapeClass::BambooStalk => {
            if !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            let older = neighbor.block() == state.block() && property(neighbor, "age") > property(state, "age");
            if direction == Direction::Up && older {
                Some(with(state, "age", if property(state, "age") == Some("0") { "1" } else { "0" }))
            } else {
                None
            }
        }
        ShapeClass::MossyCarpet => {
            if !update.survives(level, state) {
                return air();
            }
            let updated = mossy_carpet::updated(state, level, position, false);
            Some(if mossy_carpet::has_faces(updated) { updated } else { BlockState::AIR })
        }
        ShapeClass::HugeMushroom if neighbor.block() == state.block() => Some(with_flag(state, direction.name(), false)),
        ShapeClass::HugeMushroom => None,
        ShapeClass::SeaPickle => {
            if !update.survives(level, state) {
                return air();
            }
            update.waterlogged_tick(level, state);
            None
        }
        ShapeClass::BigDripleafStem => {
            if !direction.is_horizontal() && !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            update.waterlogged_tick(level, state);
            None
        }
        ShapeClass::Multiface => {
            update.waterlogged_tick(level, state);
            if !has_any_face(state) {
                return air();
            }
            if !flag(state, direction.name()) || attaches_to(level, direction, direction.relative(position), neighbor) {
                return Some(state);
            }
            let removed = with_flag(state, direction.name(), false);
            Some(if has_any_face(removed) { removed } else { BlockState::AIR })
        }
        other => unreachable!("{other:?} isn't a plant's shape class"),
    }
}

pub fn has_vine_faces(state: BlockState) -> bool {
    flag(state, "up") || VINE_SIDES.iter().any(|side| flag(state, side.name()))
}

pub fn vine_state<L: LevelReader + ?Sized>(mut state: BlockState, level: &L, position: [i32; 3]) -> BlockState {
    let up = above(position);
    if flag(state, "up") {
        state = with_flag(state, "up", attaches_to(level, Direction::Down, up, level.block(up)));
    }
    let mut above_state = None;
    for side in VINE_SIDES {
        if !flag(state, side.name()) {
            continue;
        }
        let mut supported = vine_supported(state.block(), level, position, side);
        if !supported {
            let over = *above_state.get_or_insert_with(|| level.block(up));
            supported = over.block() == state.block() && flag(over, side.name());
        }
        state = with_flag(state, side.name(), supported);
    }
    state
}

fn vine_supported<L: LevelReader + ?Sized>(vine: Block, level: &L, position: [i32; 3], side: Direction) -> bool {
    if can_attach_to(level, side, position) {
        return true;
    }
    let over = level.block(above(position));
    over.block() == vine && flag(over, side.name())
}
