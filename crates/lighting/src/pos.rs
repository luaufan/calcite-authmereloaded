const HORIZONTAL_BITS: u32 = 26;
const Y_BITS: u32 = 12;
const X_OFFSET: u32 = Y_BITS + HORIZONTAL_BITS;
const Z_OFFSET: u32 = Y_BITS;
const HORIZONTAL_MASK: i64 = (1 << HORIZONTAL_BITS) - 1;
const Y_MASK: i64 = (1 << Y_BITS) - 1;
const SECTION_X_OFFSET: u32 = 42;
const SECTION_Z_OFFSET: u32 = 20;
const SECTION_HORIZONTAL_MASK: i64 = (1 << 22) - 1;
const SECTION_Y_MASK: i64 = (1 << 20) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    pub fn ordinal(self) -> usize {
        self as usize
    }

    #[inline(always)]
    pub fn step(self) -> [i32; 3] {
        match self {
            Direction::Down => [0, -1, 0],
            Direction::Up => [0, 1, 0],
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::West => [-1, 0, 0],
            Direction::East => [1, 0, 0],
        }
    }

    #[inline(always)]
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }

    pub fn axis(self) -> usize {
        match self {
            Direction::West | Direction::East => 0,
            Direction::Down | Direction::Up => 1,
            Direction::North | Direction::South => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Node {
    #[inline(always)]
    pub fn unpack(node: i64) -> Node {
        Node { x: node_x(node), y: node_y(node), z: node_z(node) }
    }

    #[inline(always)]
    pub fn pack(self) -> i64 {
        block_node(self.x, self.y, self.z)
    }

    #[inline(always)]
    pub fn step(self, direction: Direction) -> Node {
        let [dx, dy, dz] = direction.step();
        Node { x: self.x + dx, y: self.y + dy, z: self.z + dz }
    }

    #[inline(always)]
    pub fn section(self) -> i64 {
        section_node(self.x >> 4, self.y >> 4, self.z >> 4)
    }

    #[inline(always)]
    pub fn index(self) -> usize {
        ((self.y & 15) << 8 | (self.z & 15) << 4 | self.x & 15) as usize
    }
}

#[inline(always)]
pub fn block_node(x: i32, y: i32, z: i32) -> i64 {
    (i64::from(x) & HORIZONTAL_MASK) << X_OFFSET | i64::from(y) & Y_MASK | (i64::from(z) & HORIZONTAL_MASK) << Z_OFFSET
}

#[inline(always)]
pub fn node_x(node: i64) -> i32 {
    (node >> X_OFFSET) as i32
}

#[inline(always)]
pub fn node_y(node: i64) -> i32 {
    (node << (64 - Y_BITS) >> (64 - Y_BITS)) as i32
}

#[inline(always)]
pub fn node_z(node: i64) -> i32 {
    (node << (64 - Z_OFFSET - HORIZONTAL_BITS) >> (64 - HORIZONTAL_BITS)) as i32
}

#[inline(always)]
pub fn index_neighbor(index: usize, direction: Direction) -> Option<usize> {
    match direction {
        Direction::Down => (index >> 8 != 0).then(|| index - 256),
        Direction::Up => (index >> 8 != 15).then(|| index + 256),
        Direction::North => (index >> 4 & 15 != 0).then(|| index - 16),
        Direction::South => (index >> 4 & 15 != 15).then(|| index + 16),
        Direction::West => (index & 15 != 0).then(|| index - 1),
        Direction::East => (index & 15 != 15).then(|| index + 1),
    }
}

pub fn section_node(x: i32, y: i32, z: i32) -> i64 {
    (i64::from(x) & SECTION_HORIZONTAL_MASK) << SECTION_X_OFFSET
        | i64::from(y) & SECTION_Y_MASK
        | (i64::from(z) & SECTION_HORIZONTAL_MASK) << SECTION_Z_OFFSET
}

pub fn section_x(section: i64) -> i32 {
    (section >> SECTION_X_OFFSET) as i32
}

pub fn section_y(section: i64) -> i32 {
    (section << 44 >> 44) as i32
}

pub fn section_z(section: i64) -> i32 {
    (section << 22 >> SECTION_X_OFFSET) as i32
}

pub fn section_offset(section: i64, dx: i32, dy: i32, dz: i32) -> i64 {
    section_node(section_x(section) + dx, section_y(section) + dy, section_z(section) + dz)
}

pub fn block_to_section(node: i64) -> i64 {
    section_node(node_x(node) >> 4, node_y(node) >> 4, node_z(node) >> 4)
}

pub fn zero_node(section: i64) -> i64 {
    section & !SECTION_Y_MASK
}

pub fn column_node(chunk_x: i32, chunk_z: i32) -> i64 {
    zero_node(section_node(chunk_x, 0, chunk_z))
}

pub fn nibble_index(node: i64) -> usize {
    Node::unpack(node).index()
}
