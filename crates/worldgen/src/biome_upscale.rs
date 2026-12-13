use crate::biome::Biome;
use crate::biome_manager::{fiddles, square};
use crate::block_biomes::BlockBiomes;
use crate::chunk::SECTION_QUARTS;

const SIZE: i32 = 6;
const CELLS: i32 = 5;
const CORNERS: usize = 8;

pub struct NoiseGrid {
    min_quart: [i32; 3],
    y_size: i32,
    biomes: Vec<Biome>,
}

impl NoiseGrid {
    pub fn gather([chunk_x, chunk_z]: [i32; 2], min_section_y: i32, section_count: usize, mut noise_biome: impl FnMut([i32; 3]) -> Biome) -> NoiseGrid {
        let min_quart = [(chunk_x << 2) - 1, (min_section_y << 2) - 1, (chunk_z << 2) - 1];
        let y_size = section_count as i32 * SECTION_QUARTS + 2;
        let mut biomes = Vec::with_capacity((SIZE * SIZE * y_size) as usize);
        for x in 0..SIZE {
            for z in 0..SIZE {
                for y in 0..y_size {
                    biomes.push(noise_biome([min_quart[0] + x, min_quart[1] + y, min_quart[2] + z]));
                }
            }
        }
        NoiseGrid { min_quart, y_size, biomes }
    }
}

pub struct CachedBiomes {
    grid: NoiseGrid,
    fiddles: Vec<[f64; 3]>,
}

impl CachedBiomes {
    pub fn new(grid: NoiseGrid, zoom_seed: i64) -> CachedBiomes {
        let mut fiddled = Vec::with_capacity(grid.biomes.len());
        for x in 0..SIZE {
            for z in 0..SIZE {
                for y in 0..grid.y_size {
                    let [min_x, min_y, min_z] = grid.min_quart;
                    fiddled.push(fiddles(zoom_seed, [min_x + x, min_y + y, min_z + z]));
                }
            }
        }
        CachedBiomes { grid, fiddles: fiddled }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * SIZE + z) * self.grid.y_size + y) as usize
    }

    fn noise_biome(&self, x: i32, y: i32, z: i32) -> Biome {
        self.grid.biomes[self.index(x, y, z)]
    }

    pub fn fill_section(&self, [min_x, min_y, min_z]: [i32; 3]) -> BlockBiomes {
        let section_quart_y = (min_y >> 2) - self.grid.min_quart[1];
        let count = self.possible_biome_count(section_quart_y);
        let mut biomes = BlockBiomes::sized(self.noise_biome(1, section_quart_y, 1), ceil_log2(count));
        if count > 1 {
            self.fill_upscaled(&mut biomes, [min_x, min_y, min_z]);
        }
        biomes
    }

    fn possible_biome_count(&self, section_quart_y: i32) -> usize {
        let mut distinct: Vec<Biome> = Vec::with_capacity(1);
        for x in 0..SIZE {
            for z in 0..SIZE {
                for y in 0..SIZE {
                    let biome = self.noise_biome(x, section_quart_y + y - 1, z);
                    if !distinct.contains(&biome) {
                        distinct.push(biome);
                    }
                }
            }
        }
        distinct.len()
    }

    fn fill_upscaled(&self, biomes: &mut BlockBiomes, min: [i32; 3]) {
        let below = (min[1] >> 2) - self.grid.min_quart[1] - 1;
        for quart_x in 0..CELLS {
            for quart_z in 0..CELLS {
                for quart_y in 0..CELLS {
                    let from = [cell_start(quart_x), cell_start(quart_y), cell_start(quart_z)];
                    let to = [cell_end(quart_x), cell_end(quart_y), cell_end(quart_z)];
                    let first = self.noise_biome(quart_x, below + quart_y, quart_z);
                    if self.is_uniform(first, quart_x, below + quart_y, quart_z) {
                        biomes.fill(from, to, first);
                    } else {
                        for x in from[0]..=to[0] {
                            for z in from[2]..=to[2] {
                                for y in from[1]..=to[1] {
                                    biomes.set(x, y, z, self.biome(min[0] + x, min[1] + y, min[2] + z));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn is_uniform(&self, first: Biome, x: i32, y: i32, z: i32) -> bool {
        [[0, 0, 1], [0, 1, 0], [0, 1, 1], [1, 0, 0], [1, 0, 1], [1, 1, 0], [1, 1, 1]]
            .iter()
            .all(|[dx, dy, dz]| self.noise_biome(x + dx, y + dy, z + dz) == first)
    }

    pub fn biome(&self, x: i32, y: i32, z: i32) -> Biome {
        let shifted = [x - 2, y - 2, z - 2];
        let parent: [i32; 3] = std::array::from_fn(|axis| (shifted[axis] >> 2) - self.grid.min_quart[axis]);
        let fraction = shifted.map(|value| f64::from(value & 3) / 4.0);
        let mut closest = 0;
        let mut closest_distance = f64::INFINITY;
        for corner in 0..CORNERS {
            let even = [corner & 4 == 0, corner & 2 == 0, corner & 1 == 0];
            let cell: [i32; 3] = std::array::from_fn(|axis| parent[axis] + i32::from(!even[axis]));
            let offset: [f64; 3] = std::array::from_fn(|axis| if even[axis] { fraction[axis] } else { fraction[axis] - 1.0 });
            let fiddle = self.fiddles[self.index(cell[0], cell[1], cell[2])];
            let distance = square(offset[0] + fiddle[0]) + square(offset[1] + fiddle[1]) + square(offset[2] + fiddle[2]);
            if closest_distance > distance {
                closest = corner;
                closest_distance = distance;
            }
        }
        self.noise_biome(
            parent[0] + i32::from(closest & 4 != 0),
            parent[1] + i32::from(closest & 2 != 0),
            parent[2] + i32::from(closest & 1 != 0),
        )
    }
}

fn cell_start(quart: i32) -> i32 {
    ((quart << 2) - 2).max(0)
}

fn cell_end(quart: i32) -> i32 {
    ((quart << 2) + 2).min(16) - 1
}

fn ceil_log2(value: usize) -> u8 {
    if value <= 1 { 0 } else { (usize::BITS - (value - 1).leading_zeros()) as u8 }
}
