use calcite_data::Direction;

use crate::feature::level::FeatureLevel;

pub struct Bounds {
    min: [i32; 3],
    max: [i32; 3],
}

impl Bounds {
    pub fn empty() -> Bounds {
        Bounds { min: [i32::MAX; 3], max: [i32::MIN; 3] }
    }

    pub fn include(&mut self, position: [i32; 3]) {
        self.min = std::array::from_fn(|axis| self.min[axis].min(position[axis]));
        self.max = std::array::from_fn(|axis| self.max[axis].max(position[axis]));
    }

    pub fn min(&self) -> [i32; 3] {
        self.min
    }

    pub fn size(&self) -> [i32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis] + 1)
    }

    pub fn contains(&self, position: [i32; 3]) -> bool {
        (0..3).all(|axis| (self.min[axis]..=self.max[axis]).contains(&position[axis]))
    }

    pub fn local(&self, position: [i32; 3]) -> [i32; 3] {
        std::array::from_fn(|axis| position[axis] - self.min[axis])
    }
}

pub struct VoxelShape {
    size: [i32; 3],
    bits: Vec<bool>,
}

impl VoxelShape {
    pub fn new(size: [i32; 3]) -> VoxelShape {
        let count = size.iter().map(|&length| length as usize).product();
        VoxelShape { size, bits: vec![false; count] }
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        ((x * self.size[1] + y) * self.size[2] + z) as usize
    }

    pub fn fill(&mut self, position: [i32; 3]) {
        let index = self.index(position);
        self.bits[index] = true;
    }

    pub fn is_full(&self, position: [i32; 3]) -> bool {
        self.bits[self.index(position)]
    }
}

type Map = fn(i32, i32, i32) -> [i32; 3];

pub fn update_shape_at_edge<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    flags: u32,
    shape: &VoxelShape,
    start: [i32; 3],
) {
    let [x_size, y_size, z_size] = shape.size;
    let passes: [(Direction, Direction, [i32; 3], Map); 3] = [
        (Direction::North, Direction::South, [x_size, y_size, z_size], |a, b, c| [a, b, c]),
        (Direction::Down, Direction::Up, [z_size, x_size, y_size], |a, b, c| [b, c, a]),
        (Direction::West, Direction::East, [y_size, z_size, x_size], |a, b, c| [c, a, b]),
    ];
    for (negative, positive, [a_size, b_size, c_size], map) in passes {
        for a in 0..a_size {
            for b in 0..b_size {
                let mut last_full = false;
                for c in 0..=c_size {
                    let full = c != c_size && shape.is_full(map(a, b, c));
                    if !last_full && full {
                        update_face(level, random, flags, start, map(a, b, c), negative);
                    }
                    if last_full && !full {
                        update_face(level, random, flags, start, map(a, b, c - 1), positive);
                    }
                    last_full = full;
                }
            }
        }
    }
}

fn update_face<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    flags: u32,
    start: [i32; 3],
    local: [i32; 3],
    direction: Direction,
) {
    let position: [i32; 3] = std::array::from_fn(|axis| start[axis] + local[axis]);
    let neighbor_position = direction.relative(position);
    let state = level.loading_block(position);
    let neighbor = level.loading_block(neighbor_position);
    let updated = level.update_shape(random, state, position, direction, neighbor);
    if updated != state {
        level.set_block(random, position, updated, flags & !1);
    }
    let updated_neighbor = level.update_shape(random, neighbor, neighbor_position, direction.opposite(), updated);
    if updated_neighbor != neighbor {
        level.set_block(random, neighbor_position, updated_neighbor, flags & !1);
    }
}
