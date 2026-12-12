use calcite_data::{BlockState, Direction, WallTest};
use calcite_physics::{Aabb, CollisionContext, SupportType, VoxelShape, block_collision_shape, outline_shape};

use super::{ShapeClass, UPDATE_SHAPE_ORDER, shape_classes};
use crate::feature::blocks::{property, tag, with, with_flag};
use crate::feature::level::{Blocks, LevelReader};

const NONE: &str = "none";
const LOW: &str = "low";
const TALL: &str = "tall";
const SIDES: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];
const FACE_DEPTH: f64 = 1.0e-7;
const PIXEL: f64 = 1.0 / 16.0;
const WALL_SIDE_SHAPE_OVERRIDE: &str = "minecraft:wall_side_shape_override";

pub(super) fn update_shape<L: LevelReader + ?Sized>(
    level: &L,
    class: ShapeClass,
    state: BlockState,
    position: [i32; 3],
    direction: Direction,
    neighbor: BlockState,
) -> Option<BlockState> {
    match class {
        ShapeClass::Fence if direction.is_horizontal() => {
            let connects = fence_connects(state, neighbor, faces_sturdy(level, neighbor, position, direction), direction.opposite());
            Some(with_flag(state, direction.name(), connects))
        }
        ShapeClass::IronBars if direction.is_horizontal() => {
            Some(with_flag(state, direction.name(), bars_attach(neighbor, faces_sturdy(level, neighbor, position, direction))))
        }
        ShapeClass::Stairs if direction.is_horizontal() => Some(with(state, "shape", stairs_shape(level, state, position))),
        ShapeClass::Chest => chest_shape(state, direction, neighbor, chest_can_connect_to(state, neighbor)),
        ShapeClass::Wall if direction == Direction::Up => {
            Some(wall_shape(level, state, (neighbor, Direction::Up.relative(position)), SIDES.map(|side| is_connected(state, side))))
        }
        ShapeClass::Wall if direction != Direction::Down => {
            let connected = SIDES.map(|side| {
                if side == direction {
                    wall_connects(neighbor, faces_sturdy(level, neighbor, position, direction), direction.opposite())
                } else {
                    is_connected(state, side)
                }
            });
            let above = Direction::Up.relative(position);
            Some(wall_shape(level, state, (level.block(above), above), connected))
        }
        _ => None,
    }
}

pub fn connections_from_neighbours<L: LevelReader + ?Sized>(level: &L, state: BlockState, position: [i32; 3]) -> BlockState {
    let Some(&class) = shape_classes(state.block()).first() else {
        return state;
    };
    UPDATE_SHAPE_ORDER.iter().fold(state, |state, &direction| {
        let neighbor = level.block(direction.relative(position));
        update_shape(level, class, state, position, direction, neighbor).unwrap_or(state)
    })
}

pub fn chest_connection(state: BlockState) -> Option<Direction> {
    let facing = facing(state)?;
    Some(if property(state, "type") == Some("left") { facing.clockwise() } else { facing.counter_clockwise() })
}

fn facing(state: BlockState) -> Option<Direction> {
    property(state, "facing").and_then(Direction::from_name)
}

fn faces_sturdy<L: LevelReader + ?Sized>(level: &L, neighbor: BlockState, position: [i32; 3], direction: Direction) -> bool {
    level.face_sturdy(neighbor, direction.relative(position), direction.opposite(), SupportType::Full)
}

fn gate_connects(gate: BlockState, direction: Direction) -> bool {
    facing(gate).is_some_and(|facing| facing.axis() == direction.clockwise().axis())
}

fn fence_connects(fence: BlockState, neighbor: BlockState, face_solid: bool, direction: Direction) -> bool {
    let same_fence = neighbor.in_fences() && neighbor.in_wooden_fences() == fence.in_wooden_fences();
    let gate = neighbor.is_fence_gate() && gate_connects(neighbor, direction);
    !neighbor.is_exception_for_connection() && face_solid || same_fence || gate
}

fn bars_attach(neighbor: BlockState, face_solid: bool) -> bool {
    !neighbor.is_exception_for_connection() && face_solid || neighbor.is_iron_bars() || neighbor.in_walls()
}

fn wall_connects(neighbor: BlockState, face_solid: bool, direction: Direction) -> bool {
    let gate = neighbor.is_fence_gate() && gate_connects(neighbor, direction);
    neighbor.in_walls() || !neighbor.is_exception_for_connection() && face_solid || neighbor.is_iron_bars() || gate
}

fn is_connected(wall: BlockState, side: Direction) -> bool {
    property(wall, side.name()) != Some(NONE)
}

fn wall_test_area(test: WallTest) -> [[f64; 2]; 2] {
    let [x, z] = match test {
        WallTest::Post => [[7.0, 9.0], [7.0, 9.0]],
        WallTest::North => [[7.0, 9.0], [0.0, 9.0]],
        WallTest::East => [[7.0, 16.0], [7.0, 9.0]],
        WallTest::South => [[7.0, 9.0], [7.0, 16.0]],
        WallTest::West => [[0.0, 9.0], [7.0, 9.0]],
    };
    [x.map(|pixels| pixels * PIXEL), z.map(|pixels| pixels * PIXEL)]
}

fn covers<L: LevelReader + ?Sized>(level: &L, above: BlockState, pos: [i32; 3], test: WallTest) -> bool {
    if tag(WALL_SIDE_SHAPE_OVERRIDE).contains(above.block()) {
        return face_covers(&outline_shape(above, &Blocks(level), pos, &CollisionContext::empty()), test);
    }
    if !above.has_dynamic_shape() {
        return above.covers_wall_test(test);
    }
    face_covers(&block_collision_shape(above, &Blocks(level), pos), test)
}

fn face_covers(shape: &VoxelShape, test: WallTest) -> bool {
    let face: Vec<Aabb> = shape.boxes().filter(|area| area.min[1] <= FACE_DEPTH && area.max[1] > FACE_DEPTH).collect();
    let [xs, zs] = wall_test_area(test);
    let cuts = |axis: usize, [low, high]: [f64; 2]| {
        let mut cuts: Vec<f64> = face.iter().flat_map(|area| [area.min[axis], area.max[axis]]).filter(|&cut| cut > low && cut < high).collect();
        cuts.extend([low, high]);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        cuts
    };
    let (x_cuts, z_cuts) = (cuts(0, xs), cuts(2, zs));
    let inside = |[x, z]: [f64; 2]| face.iter().any(|area| area.min[0] <= x && x <= area.max[0] && area.min[2] <= z && z <= area.max[2]);
    x_cuts.windows(2).all(|x| z_cuts.windows(2).all(|z| inside([(x[0] + x[1]) / 2.0, (z[0] + z[1]) / 2.0])))
}

fn wall_shape<L: LevelReader + ?Sized>(level: &L, state: BlockState, (above, above_pos): (BlockState, [i32; 3]), connected: [bool; 4]) -> BlockState {
    let tests = [WallTest::North, WallTest::East, WallTest::South, WallTest::West];
    let sides = SIDES.iter().zip(connected).zip(tests).fold(state, |state, ((side, connects), test)| {
        let height = match (connects, covers(level, above, above_pos, test)) {
            (false, _) => NONE,
            (true, true) => TALL,
            (true, false) => LOW,
        };
        with(state, side.name(), height)
    });
    with_flag(sides, "up", raises_post(level, sides, (above, above_pos)))
}

fn raises_post<L: LevelReader + ?Sized>(level: &L, state: BlockState, (above, above_pos): (BlockState, [i32; 3])) -> bool {
    if above.is_wall_block() && property(above, "up") == Some("true") {
        return true;
    }
    let [north, east, south, west] = SIDES.map(|side| property(state, side.name()).unwrap_or(NONE));
    let [north_none, east_none, south_none, west_none] = [north, east, south, west].map(|side| side == NONE);
    let corner = north_none && south_none && west_none && east_none || north_none != south_none || west_none != east_none;
    if corner {
        return true;
    }
    let high = north == TALL && south == TALL || east == TALL && west == TALL;
    !high && (above.in_wall_post_override() || covers(level, above, above_pos, WallTest::Post))
}

fn stairs_shape<L: LevelReader + ?Sized>(level: &L, state: BlockState, position: [i32; 3]) -> &'static str {
    let (Some(facing), Some(half)) = (facing(state), property(state, "half")) else {
        return "straight";
    };
    let behind = level.block(facing.relative(position));
    if behind.is_stairs() && property(behind, "half") == Some(half) {
        let behind_facing = self::facing(behind).unwrap_or(facing);
        if behind_facing.axis() != facing.axis() && can_take_shape(level, facing, half, position, behind_facing.opposite()) {
            return if behind_facing == facing.counter_clockwise() { "outer_left" } else { "outer_right" };
        }
    }
    let front = level.block(facing.opposite().relative(position));
    if front.is_stairs() && property(front, "half") == Some(half) {
        let front_facing = self::facing(front).unwrap_or(facing);
        if front_facing.axis() != facing.axis() && can_take_shape(level, facing, half, position, front_facing) {
            return if front_facing == facing.counter_clockwise() { "inner_left" } else { "inner_right" };
        }
    }
    "straight"
}

fn can_take_shape<L: LevelReader + ?Sized>(level: &L, facing: Direction, half: &str, position: [i32; 3], toward: Direction) -> bool {
    let neighbor = level.block(toward.relative(position));
    !neighbor.is_stairs() || self::facing(neighbor) != Some(facing) || property(neighbor, "half") != Some(half)
}

pub fn chest_can_connect_to(chest: BlockState, neighbor: BlockState) -> bool {
    if shape_classes(chest.block()).contains(&ShapeClass::CopperChest) {
        return tag("minecraft:copper_chests").contains(neighbor.block()) && neighbor.block().property("type").is_some();
    }
    neighbor.block() == chest.block()
}

pub(super) fn copper_chest_shape(shaped: BlockState, direction: Direction, neighbor: BlockState) -> BlockState {
    let joined = property(shaped, "type") != Some("single") && chest_connection(shaped) == Some(direction);
    if chest_can_connect_to(shaped, neighbor) && joined { neighbor.block().with_properties_of(shaped) } else { shaped }
}

fn chest_shape(state: BlockState, direction: Direction, neighbor: BlockState, connects: bool) -> Option<BlockState> {
    if connects && direction.is_horizontal() {
        let joins = property(state, "type") == Some("single")
            && property(neighbor, "type").is_some_and(|kind| kind != "single")
            && facing(state) == facing(neighbor)
            && chest_connection(neighbor) == Some(direction.opposite());
        if joins {
            return Some(with(state, "type", if property(neighbor, "type") == Some("left") { "right" } else { "left" }));
        }
    } else if chest_connection(state) == Some(direction) {
        return Some(with(state, "type", "single"));
    }
    None
}
