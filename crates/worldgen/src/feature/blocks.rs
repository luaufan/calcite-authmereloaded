use std::cell::{Cell, RefCell};
use std::sync::{LazyLock, Mutex, OnceLock};

use calcite_data::{Block, BlockState, Direction, NameMap};

use crate::tags::BlockTag;

pub use calcite_random::shuffle;

pub const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

#[inline]
pub fn tag(name: &'static str) -> &'static BlockTag {
    static TAGS: LazyLock<Mutex<NameMap<&'static BlockTag>>> = LazyLock::new(Default::default);
    thread_local! {
        static LAST: Cell<(*const u8, usize, Option<&'static BlockTag>)> = const { Cell::new((std::ptr::null(), 0, None)) };
        static LOCAL: RefCell<NameMap<&'static BlockTag>> = RefCell::default();
    }
    let (ptr, len, cached) = LAST.get();
    if let Some(tag) = cached
        && ptr == name.as_ptr()
        && len == name.len()
    {
        return tag;
    }
    let found = LOCAL.with_borrow(|local| local.get(name).copied());
    let resolved = match found {
        Some(tag) => tag,
        None => LOCAL.with_borrow_mut(|local| {
            *local.entry(name).or_insert_with(|| {
                let mut tags = TAGS.lock().expect("the tag cache is never poisoned");
                tags.entry(name).or_insert_with(|| Box::leak(Box::new(BlockTag::load(name))))
            })
        }),
    };
    LAST.set((name.as_ptr(), name.len(), Some(resolved)));
    resolved
}

pub fn block(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block"))
}

pub fn property(state: BlockState, name: &str) -> Option<&'static str> {
    let property = state.block().property(name)?;
    Some(property.values()[state.value(property)?])
}

pub fn flag(state: BlockState, name: &str) -> bool {
    property(state, name) == Some("true")
}

pub fn with(state: BlockState, name: &str, value: &str) -> BlockState {
    state.with_named(name, value).unwrap_or_else(|| panic!("{} has the property {name}={value}", state.block().name()))
}

pub fn try_with(state: BlockState, name: &str, value: &str) -> BlockState {
    if state.block().property(name).is_some() { with(state, name, value) } else { state }
}

pub fn with_flag(state: BlockState, name: &str, value: bool) -> BlockState {
    with(state, name, if value { "true" } else { "false" })
}

pub fn axis_name(direction: Direction) -> &'static str {
    match direction {
        Direction::West | Direction::East => "x",
        Direction::Down | Direction::Up => "y",
        Direction::North | Direction::South => "z",
    }
}

pub fn try_axis(state: BlockState, direction: Direction) -> BlockState {
    try_with(state, "axis", axis_name(direction))
}

pub fn offset([x, y, z]: [i32; 3], dx: i32, dy: i32, dz: i32) -> [i32; 3] {
    [x + dx, y + dy, z + dz]
}

pub fn relative(position: [i32; 3], direction: Direction, distance: i32) -> [i32; 3] {
    let [dx, dy, dz] = direction.offset();
    offset(position, dx * distance, dy * distance, dz * distance)
}

pub fn above(position: [i32; 3]) -> [i32; 3] {
    offset(position, 0, 1, 0)
}

pub fn below(position: [i32; 3]) -> [i32; 3] {
    offset(position, 0, -1, 0)
}

pub fn dist_manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    let distance = |axis: usize| (b[axis] - a[axis]).abs() as f32;
    (distance(0) + distance(1) + distance(2)) as i32
}

pub struct Known {
    pub leaves: &'static BlockTag,
    pub logs: &'static BlockTag,
    pub replaceable_by_trees: &'static BlockTag,
    pub prevents_leaf_decay: &'static BlockTag,
    pub vine: Block,
    pub water: Block,
}

pub fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| Known {
        leaves: tag("minecraft:leaves"),
        logs: tag("minecraft:logs"),
        replaceable_by_trees: tag("minecraft:replaceable_by_trees"),
        prevents_leaf_decay: tag("minecraft:prevents_nearby_leaf_decay"),
        vine: block("minecraft:vine"),
        water: block("minecraft:water"),
    })
}

pub fn valid_tree_pos(state: BlockState) -> bool {
    state.is_air() || known().replaceable_by_trees.contains(state.block())
}

pub fn leaf_distance(state: BlockState) -> Option<i32> {
    if known().prevents_leaf_decay.contains(state.block()) {
        return Some(0);
    }
    let property = state.block().property("distance")?;
    if property.values().first() != Some(&"1") {
        return None;
    }
    Some(state.value(property)? as i32 + 1)
}
