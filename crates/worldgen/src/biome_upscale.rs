use std::cell::Cell;

use crate::biome::Biome;
use crate::biome_manager::{fiddles, square};
use crate::block_biomes::{BlockBiomes, BlockBiomesBuilder};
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
    zoom_seed: i64,
    fiddles: Vec<Cell<[f64; 3]>>,
}

impl CachedBiomes {
    pub fn new(grid: NoiseGrid, zoom_seed: i64) -> CachedBiomes {
        let len = grid.biomes.len();
        CachedBiomes {
            grid,
            zoom_seed,
            fiddles: vec![Cell::new([f64::NAN; 3]); len],
        }
    }

    #[inline(always)]
    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * SIZE + z) * self.grid.y_size + y) as usize
    }

    #[inline(always)]
    fn noise_biome(&self, x: i32, y: i32, z: i32) -> Biome {
        self.grid.biomes[self.index(x, y, z)]
    }

    #[inline]
    fn fiddle(&self, x: i32, y: i32, z: i32) -> [f64; 3] {
        let idx = self.index(x, y, z);
        let cached = self.fiddles[idx].get();
        if !cached[0].is_nan() {
            return cached;
        }
        let [min_x, min_y, min_z] = self.grid.min_quart;
        let computed = fiddles(self.zoom_seed, [min_x + x, min_y + y, min_z + z]);
        self.fiddles[idx].set(computed);
        computed
    }

    pub fn fill_section(&self, [min_x, min_y, min_z]: [i32; 3]) -> BlockBiomes {
        let section_quart_y = (min_y >> 2) - self.grid.min_quart[1];
        let count = self.possible_biome_count(section_quart_y);
        let initial = self.noise_biome(1, section_quart_y, 1);
        if count <= 1 {
            return BlockBiomes::uniform(initial);
        }
        let mut builder = BlockBiomes::builder(initial, ceil_log2(count));
        self.fill_upscaled(&mut builder, [min_x, min_y, min_z]);
        builder.finish()
    }

    fn possible_biome_count(&self, section_quart_y: i32) -> usize {
        let mut distinct = [0 as Biome; 64];
        let mut len = 0usize;
        let mut extra: Vec<Biome> = Vec::new();
        for x in 0..SIZE {
            for z in 0..SIZE {
                let base = self.index(x, section_quart_y - 1, z);
                for &biome in &self.grid.biomes[base..base + SIZE as usize] {
                    if distinct[..len].contains(&biome) {
                        continue;
                    }
                    if len < distinct.len() {
                        distinct[len] = biome;
                        len += 1;
                    } else if !extra.contains(&biome) {
                        extra.push(biome);
                    }
                }
            }
        }
        len + extra.len()
    }

    fn fill_upscaled(&self, biomes: &mut BlockBiomesBuilder, min: [i32; 3]) {
        let below = (min[1] >> 2) - self.grid.min_quart[1] - 1;
        for quart_x in 0..CELLS {
            for quart_z in 0..CELLS {
                for quart_y in 0..CELLS {
                    let from = [cell_start(quart_x), cell_start(quart_y), cell_start(quart_z)];
                    let to = [cell_end(quart_x), cell_end(quart_y), cell_end(quart_z)];
                    let py = below + quart_y;
                    let first = self.noise_biome(quart_x, py, quart_z);
                    if self.is_uniform(first, quart_x, py, quart_z) {
                        let id = biomes.register(first);
                        biomes.fill_id(from, to, id);
                    } else {
                        let corner_fiddles = [
                            self.fiddle(quart_x, py, quart_z),
                            self.fiddle(quart_x, py, quart_z + 1),
                            self.fiddle(quart_x, py + 1, quart_z),
                            self.fiddle(quart_x, py + 1, quart_z + 1),
                            self.fiddle(quart_x + 1, py, quart_z),
                            self.fiddle(quart_x + 1, py, quart_z + 1),
                            self.fiddle(quart_x + 1, py + 1, quart_z),
                            self.fiddle(quart_x + 1, py + 1, quart_z + 1),
                        ];
                        let corner_biomes = [
                            first,
                            self.noise_biome(quart_x, py, quart_z + 1),
                            self.noise_biome(quart_x, py + 1, quart_z),
                            self.noise_biome(quart_x, py + 1, quart_z + 1),
                            self.noise_biome(quart_x + 1, py, quart_z),
                            self.noise_biome(quart_x + 1, py, quart_z + 1),
                            self.noise_biome(quart_x + 1, py + 1, quart_z),
                            self.noise_biome(quart_x + 1, py + 1, quart_z + 1),
                        ];
                        let mut corner_ids = [u8::MAX; CORNERS];
                        let y_start = from[1];
                        let y_count = (to[1] - y_start + 1) as usize;
                        let mut dy2 = [[0.0f64; CORNERS]; 4];
                        for yi in 0..y_count {
                            let y = y_start + yi as i32;
                            let fy = f64::from((min[1] + y - 2) & 3) * 0.25;
                            let fy1 = fy - 1.0;
                            dy2[yi] = [
                                square(fy + corner_fiddles[0][1]),
                                square(fy + corner_fiddles[1][1]),
                                square(fy1 + corner_fiddles[2][1]),
                                square(fy1 + corner_fiddles[3][1]),
                                square(fy + corner_fiddles[4][1]),
                                square(fy + corner_fiddles[5][1]),
                                square(fy1 + corner_fiddles[6][1]),
                                square(fy1 + corner_fiddles[7][1]),
                            ];
                        }
                        for x in from[0]..=to[0] {
                            let fx = f64::from((min[0] + x - 2) & 3) * 0.25;
                            let fx1 = fx - 1.0;
                            let dx2 = [
                                square(fx + corner_fiddles[0][0]),
                                square(fx + corner_fiddles[1][0]),
                                square(fx + corner_fiddles[2][0]),
                                square(fx + corner_fiddles[3][0]),
                                square(fx1 + corner_fiddles[4][0]),
                                square(fx1 + corner_fiddles[5][0]),
                                square(fx1 + corner_fiddles[6][0]),
                                square(fx1 + corner_fiddles[7][0]),
                            ];
                            for z in from[2]..=to[2] {
                                let fz = f64::from((min[2] + z - 2) & 3) * 0.25;
                                let fz1 = fz - 1.0;
                                let dz2 = [
                                    square(fz + corner_fiddles[0][2]),
                                    square(fz1 + corner_fiddles[1][2]),
                                    square(fz + corner_fiddles[2][2]),
                                    square(fz1 + corner_fiddles[3][2]),
                                    square(fz + corner_fiddles[4][2]),
                                    square(fz1 + corner_fiddles[5][2]),
                                    square(fz + corner_fiddles[6][2]),
                                    square(fz1 + corner_fiddles[7][2]),
                                ];
                                for yi in 0..y_count {
                                    let y = y_start + yi as i32;
                                    let dy2_row = &dy2[yi];
                                    let mut closest = 0;
                                    let mut closest_distance = f64::INFINITY;
                                    for corner in 0..CORNERS {
                                        let distance = dx2[corner] + dy2_row[corner] + dz2[corner];
                                        if closest_distance > distance {
                                            closest = corner;
                                            closest_distance = distance;
                                        }
                                    }
                                    let mut id = corner_ids[closest];
                                    if id == u8::MAX {
                                        id = biomes.register(corner_biomes[closest]);
                                        corner_ids[closest] = id;
                                    }
                                    biomes.set_id(x, y, z, id);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn is_uniform(&self, first: Biome, x: i32, y: i32, z: i32) -> bool {
        let y_size = self.grid.y_size as usize;
        let b00 = self.index(x, y, z);
        let b01 = b00 + y_size;
        let b10 = b00 + SIZE as usize * y_size;
        let b11 = b10 + y_size;
        let biomes = &self.grid.biomes;
        biomes[b00 + 1] == first
            && biomes[b01] == first
            && biomes[b01 + 1] == first
            && biomes[b10] == first
            && biomes[b10 + 1] == first
            && biomes[b11] == first
            && biomes[b11 + 1] == first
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
            let fiddle = self.fiddle(cell[0], cell[1], cell[2]);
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
