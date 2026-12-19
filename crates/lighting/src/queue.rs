use std::collections::VecDeque;

use crate::pos::Direction;

const LEVEL_MASK: u16 = 15;
const ALL_DIRECTIONS: u16 = 0b11_1111 << 4;
const FROM_EMPTY_SHAPE: u16 = 1 << 10;
const FROM_EMISSION: u16 = 1 << 11;

pub(crate) const PULL_LIGHT_IN: u16 = decrease_all_directions(1);

#[derive(Default)]
pub(crate) struct Queue(VecDeque<(i64, u16)>);

impl Queue {
    #[inline(always)]
    pub(crate) fn push(&mut self, node: i64, entry: u16) {
        self.0.push_back((node, entry));
    }

    #[inline(always)]
    pub(crate) fn pop(&mut self) -> Option<(i64, u16)> {
        self.0.pop_front()
    }

    #[inline(always)]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

const fn with_level(entry: u16, level: u8) -> u16 {
    entry & !LEVEL_MASK | level as u16 & LEVEL_MASK
}

const fn direction_bit(direction: Direction) -> u16 {
    1 << (direction as u16 + 4)
}

const fn empty_shape_flag(from_empty_shape: bool) -> u16 {
    if from_empty_shape { FROM_EMPTY_SHAPE } else { 0 }
}

pub(crate) const fn decrease_skip_one_direction(old_level: u8, skip: Direction) -> u16 {
    with_level(ALL_DIRECTIONS & !direction_bit(skip), old_level)
}

pub(crate) const fn decrease_all_directions(old_level: u8) -> u16 {
    with_level(ALL_DIRECTIONS, old_level)
}

pub(crate) const fn increase_from_emission(level: u8, from_empty_shape: bool) -> u16 {
    with_level(ALL_DIRECTIONS | FROM_EMISSION | empty_shape_flag(from_empty_shape), level)
}

pub(crate) const fn increase_skip_one_direction(level: u8, from_empty_shape: bool, skip: Direction) -> u16 {
    with_level(ALL_DIRECTIONS & !direction_bit(skip) | empty_shape_flag(from_empty_shape), level)
}

pub(crate) const fn increase_only_one_direction(level: u8, from_empty_shape: bool, direction: Direction) -> u16 {
    with_level(empty_shape_flag(from_empty_shape) | direction_bit(direction), level)
}

pub(crate) fn increase_sky_source(down: bool, north: bool, south: bool, west: bool, east: bool) -> u16 {
    let mut entry = with_level(0, 15);
    for (wanted, direction) in [
        (down, Direction::Down),
        (north, Direction::North),
        (south, Direction::South),
        (west, Direction::West),
        (east, Direction::East),
    ] {
        if wanted {
            entry |= direction_bit(direction);
        }
    }
    entry
}

#[inline(always)]
pub(crate) fn from_level(entry: u16) -> u8 {
    (entry & LEVEL_MASK) as u8
}

#[inline(always)]
pub(crate) fn is_from_empty_shape(entry: u16) -> bool {
    entry & FROM_EMPTY_SHAPE != 0
}

#[inline(always)]
pub(crate) fn is_increase_from_emission(entry: u16) -> bool {
    entry & FROM_EMISSION != 0
}

#[inline(always)]
pub(crate) fn propagates(entry: u16, direction: Direction) -> bool {
    entry & direction_bit(direction) != 0
}
