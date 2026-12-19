use crate::mth::floor;

const COLUMNS: usize = 256;
const WORD_BITS: usize = 64;

pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: usize,
    words: Vec<u64>,
}

impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> CarvingMask {
        let height = (max_y - min_y + 1).max(0) as usize;
        CarvingMask {
            min_y,
            max_y,
            height,
            words: vec![0; (COLUMNS * height).div_ceil(WORD_BITS)],
        }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    pub fn carve(&mut self, x: i32, y: i32, z: i32) {
        let index = (y - self.min_y) as usize + (z + (x << 4)) as usize * self.height;
        self.words[index / WORD_BITS] |= 1 << (index % WORD_BITS);
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    fn is_set(&self, index: usize) -> bool {
        self.words[index / WORD_BITS] >> (index % WORD_BITS) & 1 != 0
    }

    pub fn apply_filter(&mut self, test: impl Fn(i32, i32, i32) -> bool) {
        if self.is_empty() {
            return;
        }
        let mut index = 0;
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..self.height {
                    if self.is_set(index) && !test(x, y as i32 + self.min_y, z) {
                        self.words[index / WORD_BITS] &= !(1 << (index % WORD_BITS));
                    }
                    index += 1;
                }
            }
        }
    }

    #[inline]
    pub fn is_carved(&self, x: i32, y: i32, z: i32) -> bool {
        let offset = y - self.min_y;
        offset >= 0 && (offset as usize) < self.height && self.is_set(offset as usize + (z + (x << 4)) as usize * self.height)
    }

    #[inline]
    pub fn highest_carved_in(&self, x: i32, z: i32, y_low: i32, y_high: i32) -> Option<i32> {
        let lo = y_low.max(self.min_y);
        let hi = y_high.min(self.max_y);
        if lo > hi {
            return None;
        }
        let col_base = (z + (x << 4)) as usize * self.height;
        let bit_lo = col_base + (lo - self.min_y) as usize;
        let bit_hi = col_base + (hi - self.min_y) as usize;
        let w_lo = bit_lo >> 6;
        let w_hi = bit_hi >> 6;
        for w in (w_lo..=w_hi).rev() {
            let mut word = self.words[w];
            if w == w_hi {
                word &= u64::MAX >> (63 - (bit_hi & 63));
            }
            if w == w_lo {
                word &= u64::MAX << (bit_lo & 63);
            }
            if word != 0 {
                let bit = (w << 6) + (63 - word.leading_zeros() as usize);
                return Some(self.min_y + (bit - col_base) as i32);
            }
        }
        None
    }
}

pub fn carve_ellipsoid(
    chunk: [i32; 2],
    [x, y, z]: [f64; 3],
    horizontal_radius: f64,
    vertical_radius: f64,
    mask: &mut CarvingMask,
    mut skip: impl FnMut(f64, f64, f64, i32) -> bool,
) {
    let min_block = [chunk[0] << 4, chunk[1] << 4];
    let center = [f64::from(min_block[0] + 8), f64::from(min_block[1] + 8)];
    let max_delta = 16.0 + horizontal_radius * 2.0;
    if (x - center[0]).abs() > max_delta || (z - center[1]).abs() > max_delta {
        return;
    }
    let min_x = (floor(x - horizontal_radius) - min_block[0] - 1).max(0);
    let max_x = (floor(x + horizontal_radius) - min_block[0]).min(15);
    let min_y = (floor(y - vertical_radius) - 1).max(mask.min_y());
    let max_y = (floor(y + vertical_radius) + 1).min(mask.max_y());
    let min_z = (floor(z - horizontal_radius) - min_block[1] - 1).max(0);
    let max_z = (floor(z + horizontal_radius) - min_block[1]).min(15);
    for x_index in min_x..=max_x {
        let xd = (f64::from(min_block[0] + x_index) + 0.5 - x) / horizontal_radius;
        for z_index in min_z..=max_z {
            let zd = (f64::from(min_block[1] + z_index) + 0.5 - z) / horizontal_radius;
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            let mut world_y = max_y;
            while world_y > min_y {
                let yd = (f64::from(world_y) - 0.5 - y) / vertical_radius;
                if !skip(xd, yd, zd, world_y) {
                    mask.carve(x_index, world_y, z_index);
                }
                world_y -= 1;
            }
        }
    }
}

pub fn can_reach(chunk: [i32; 2], x: f64, z: f64, step: i32, total_steps: i32, thickness: f32) -> bool {
    let middle = [f64::from((chunk[0] << 4) + 8), f64::from((chunk[1] << 4) + 8)];
    let xd = x - middle[0];
    let zd = z - middle[1];
    let remaining = f64::from(total_steps - step);
    let reach = f64::from(thickness + 2.0 + 16.0);
    xd * xd + zd * zd - remaining * remaining <= reach * reach
}
