use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use calcite_data::BlockState;
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::compile::Function;
use crate::context::SamplerContext;
use crate::mth::{block_key, block_key_x, block_key_y, block_key_z};
use crate::random_state::RandomState;
use crate::seeding::Positional;
use crate::volume::Volume;

use super::{FluidPicker, FluidStatus, Samplers};

mod cell_fluid;

#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(u64::from(b));
        }
    }

    fn write_i64(&mut self, value: i64) {
        let mut x = value as u64;
        x ^= x >> 30;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 27;
        self.0 = x;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<KeyHasher>>;

const X_RANGE: i32 = 10;
const Y_RANGE: i32 = 9;
const Z_RANGE: i32 = 10;
const Y_SPACING: i32 = 12;
const SAMPLE_OFFSET_X: i32 = -5;
const SAMPLE_OFFSET_Y: i32 = 1;
const SAMPLE_OFFSET_Z: i32 = -5;
const SURFACE_OFFSET: i32 = 8;
const CANDIDATES: usize = 12;
const ORDER_SPAN: i64 = 16;
const FLOWING_UPDATE_DIFF: i32 = 44;
const SIMILARITY_ZERO_DIFF: i32 = 25;
const ORDER_TAG: [u32; CANDIDATES] = [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4];
const BARRIER: usize = 0;
const FLOODEDNESS: usize = 1;
const SPREAD: usize = 2;
const LAVA: usize = 3;
const EXCLUSION: usize = 4;
const SURFACE_LEVEL: usize = 5;

const UNIFORM_PROBE_HITS: u32 = 8;

struct CandidateCache {
    anchor: [i32; 3],
    x: i32,
    z: i32,
    y_min: i32,
    y_max: i32,
    max_y: i32,
    anchor_hits: u32,
    anchor_probed: bool,
    uniform: Option<FluidStatus>,
    index: [usize; CANDIDATES],
    loc_x: [i32; CANDIDATES],
    loc_z: [i32; CANDIDATES],
    horiz: [i32; CANDIDATES],
    y: [i32; CANDIDATES],
}

impl CandidateCache {
    fn empty() -> Self {
        Self {
            anchor: [i32::MIN; 3],
            x: 0,
            z: 0,
            y_min: 1,
            y_max: 0,
            max_y: i32::MIN,
            anchor_hits: 0,
            anchor_probed: false,
            uniform: None,
            index: [0; CANDIDATES],
            loc_x: [0; CANDIDATES],
            loc_z: [0; CANDIDATES],
            horiz: [0; CANDIDATES],
            y: [0; CANDIDATES],
        }
    }

    #[inline(always)]
    fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        x == self.x && z == self.z && y >= self.y_min && y <= self.y_max
    }

    #[inline(always)]
    fn uniform_at(&self, x: i32, y: i32, z: i32) -> Option<FluidStatus> {
        if self.contains(x, y, z) { self.uniform } else { None }
    }

    #[inline(always)]
    fn order_of(key: u32) -> usize {
        (ORDER_SPAN as u32 - 1 - (key & 15)) as usize
    }

    #[inline(always)]
    fn index_of(&self, key: u32) -> usize {
        self.index[Self::order_of(key)]
    }

    #[inline(always)]
    fn rank_keys(&self, y: i32) -> ([u32; CANDIDATES], u32, u32) {
        let mut keys = [0u32; CANDIDATES];
        for i in 0..CANDIDATES {
            let dy = self.y[i].wrapping_sub(y);
            let distance = self.horiz[i].wrapping_add(dy.wrapping_mul(dy)) as u32;
            keys[i] = (distance << 4) | ORDER_TAG[i];
        }
        let g0 = top2_4(keys[0], keys[1], keys[2], keys[3]);
        let g1 = top2_4(keys[4], keys[5], keys[6], keys[7]);
        let g2 = top2_4(keys[8], keys[9], keys[10], keys[11]);
        let (k0, k1) = merge2(merge2(g0, g1), g2);
        (keys, k0, k1)
    }

    #[inline(always)]
    fn next_key(keys: &[u32; CANDIDATES], after: u32) -> u32 {
        let mut best = u32::MAX;
        for &key in keys {
            if key > after {
                best = best.min(key);
            }
        }
        best
    }
}

pub struct NoiseBasedAquifer {
    functions: [Function; 6],
    random: Positional,
    picker: FluidPicker,
    statuses: Vec<Option<FluidStatus>>,
    locations: Vec<i64>,
    should_schedule_fluid_update: bool,
    skip_sampling_above_y: i32,
    min_grid: [i32; 3],
    grid_size_x: i32,
    grid_size_z: i32,
    surface_levels: FastMap<i64, i32>,
    candidates: CandidateCache,
}

impl NoiseBasedAquifer {
    pub(super) fn new(
        state: &RandomState,
        ctx: &mut SamplerContext,
        functions: [Function; 6],
        picker: FluidPicker,
        volume: &Volume,
    ) -> NoiseBasedAquifer {
        let min_grid = [
            grid_x(volume.min_x.wrapping_add(SAMPLE_OFFSET_X)),
            grid_y(volume.min_y.wrapping_add(SAMPLE_OFFSET_Y)) - 1,
            grid_x(volume.min_z.wrapping_add(SAMPLE_OFFSET_Z)),
        ];
        let max_grid_x = grid_x(volume.max_x().wrapping_add(SAMPLE_OFFSET_X)) + 1;
        let max_grid_y = grid_y(volume.max_y().wrapping_add(SAMPLE_OFFSET_Y)) + 1;
        let max_grid_z = grid_x(volume.max_z().wrapping_add(SAMPLE_OFFSET_Z)) + 1;
        let grid_size_x = max_grid_x - min_grid[0] + 1;
        let grid_size_y = max_grid_y - min_grid[1] + 1;
        let grid_size_z = max_grid_z - min_grid[2] + 1;
        let total = (grid_size_x * grid_size_y * grid_size_z) as usize;
        let mut aquifer = NoiseBasedAquifer {
            functions,
            random: state.aquifer_random(),
            picker,
            statuses: vec![None; total],
            locations: vec![i64::MAX; total],
            should_schedule_fluid_update: false,
            skip_sampling_above_y: 0,
            min_grid,
            grid_size_x,
            grid_size_z,
            surface_levels: FastMap::default(),
            candidates: CandidateCache::empty(),
        };
        let max_surface = aquifer.max_surface_level(
            state,
            ctx,
            [from_grid_x(min_grid[0], 0), from_grid_x(min_grid[2], 0)],
            [from_grid_x(max_grid_x, 9), from_grid_x(max_grid_z, 9)],
        );
        let skip_grid_y = grid_y(max_surface + SURFACE_OFFSET + Y_SPACING) + 1;
        aquifer.skip_sampling_above_y = from_grid_y(skip_grid_y, 11) - 1;
        aquifer
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        let x = x - self.min_grid[0];
        let y = y - self.min_grid[1];
        let z = z - self.min_grid[2];
        ((y * self.grid_size_z + z) * self.grid_size_x + x) as usize
    }

    #[inline]
    pub(super) fn air_above_y(&self) -> i32 {
        self.skip_sampling_above_y.max(self.picker.air_above_y())
    }

    pub(super) fn should_schedule_fluid_update(&self) -> bool {
        self.should_schedule_fluid_update
    }

    #[inline(always)]
    fn uniform_block(&self, [x, y, z]: [i32; 3], status: FluidStatus) -> Option<BlockState> {
        let fluid_state = status.at(y);
        if fluid_state.block() != self.picker.water
            || self.picker.compute_fluid(x, y - 1, z).at(y - 1).block() != self.picker.lava
        {
            Some(fluid_state)
        } else {
            None
        }
    }

    pub(super) fn fill_column(
        &mut self,
        samplers: &mut Samplers,
        [x, min_y, z]: [i32; 3],
        step_y: i32,
        densities: &[f32],
        blocks: &mut [Option<BlockState>],
        fluid_updates: &mut [bool],
    ) {
        let skip_above = self.skip_sampling_above_y;
        let lava = self.picker.lava;
        let lava_state = self.picker.lava_state();
        let mut safe_until_y = i32::MIN;
        let mut safe_status = FluidStatus { level: i32::MIN, fluid: BlockState::AIR };
        let mut y = min_y;
        for i in 0..densities.len() {
            let d = densities[i];
            if d > 0.0 {
                blocks[i] = None;
                fluid_updates[i] = false;
                y = y.wrapping_add(step_y);
                continue;
            }
            let global = self.picker.compute_fluid(x, y, z);
            if y > skip_above {
                blocks[i] = Some(global.at(y));
                fluid_updates[i] = false;
                y = y.wrapping_add(step_y);
                continue;
            }
            if global.at(y).block() == lava {
                blocks[i] = Some(lava_state);
                fluid_updates[i] = false;
                y = y.wrapping_add(step_y);
                continue;
            }
            if step_y == 1 && y <= safe_until_y {
                blocks[i] = Some(safe_status.at(y));
                fluid_updates[i] = false;
                y = y.wrapping_add(1);
                continue;
            }
            if let Some(status) = self.candidates.uniform_at(x, y, z)
                && let Some(fluid_state) = self.uniform_block([x, y, z], status)
            {
                blocks[i] = Some(fluid_state);
                fluid_updates[i] = false;
                y = y.wrapping_add(step_y);
                continue;
            }
            let (block, run_end, run_status) = self.compute_near_aquifers_run(samplers, [x, y, z], f64::from(d));
            blocks[i] = block;
            fluid_updates[i] = block.is_some() && block != Some(BlockState::AIR) && self.should_schedule_fluid_update;
            if step_y == 1 && run_end > y {
                safe_until_y = run_end;
                safe_status = run_status;
            }
            y = y.wrapping_add(step_y);
        }
    }

    #[inline]
    pub(super) fn compute_substance(&mut self, samplers: &mut Samplers, [x, y, z]: [i32; 3], density: f64) -> Option<BlockState> {
        if density > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }
        let global = self.picker.compute_fluid(x, y, z);
        if y > self.skip_sampling_above_y {
            self.should_schedule_fluid_update = false;
            return Some(global.at(y));
        }
        if global.at(y).block() == self.picker.lava {
            self.should_schedule_fluid_update = false;
            return Some(self.picker.lava_state());
        }
        if let Some(status) = self.candidates.uniform_at(x, y, z)
            && let Some(fluid_state) = self.uniform_block([x, y, z], status)
        {
            self.should_schedule_fluid_update = false;
            return Some(fluid_state);
        }
        self.compute_near_aquifers_run(samplers, [x, y, z], density).0
    }

    fn prepare_candidates(&mut self, x: i32, y: i32, z: i32) {
        if self.candidates.contains(x, y, z) {
            return;
        }
        let anchor = [grid_x(x + SAMPLE_OFFSET_X), grid_y(y + SAMPLE_OFFSET_Y), grid_x(z + SAMPLE_OFFSET_Z)];
        if anchor != self.candidates.anchor {
            let mut next = 0;
            let mut max_cy = i32::MIN;
            for offset_x in 0..=1 {
                for offset_y in -1..=1 {
                    for offset_z in 0..=1 {
                        let grid = [anchor[0] + offset_x, anchor[1] + offset_y, anchor[2] + offset_z];
                        let index = self.index(grid[0], grid[1], grid[2]);
                        let location = self.location(index, grid);
                        let cy = block_key_y(location);
                        self.candidates.index[next] = index;
                        self.candidates.loc_x[next] = block_key_x(location);
                        self.candidates.loc_z[next] = block_key_z(location);
                        self.candidates.y[next] = cy;
                        max_cy = max_cy.max(cy);
                        next += 1;
                    }
                }
            }
            self.candidates.anchor = anchor;
            self.candidates.max_y = max_cy;
            self.candidates.anchor_hits = 0;
            self.candidates.anchor_probed = false;
            self.candidates.y_min = anchor[1].wrapping_mul(Y_SPACING).wrapping_sub(SAMPLE_OFFSET_Y);
            self.candidates.y_max = self.candidates.y_min.wrapping_add(Y_SPACING - 1);
        }
        for i in 0..CANDIDATES {
            let dx = self.candidates.loc_x[i].wrapping_sub(x);
            let dz = self.candidates.loc_z[i].wrapping_sub(z);
            self.candidates.horiz[i] = dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz));
        }
        let mut uniform: Option<FluidStatus> = None;
        let mut all_uniform = true;
        for &index in &self.candidates.index {
            match (uniform, self.statuses[index]) {
                (_, None) => {
                    all_uniform = false;
                    break;
                }
                (None, Some(s)) => uniform = Some(s),
                (Some(u), Some(s)) if u != s => {
                    all_uniform = false;
                    break;
                }
                _ => {}
            }
        }
        self.candidates.x = x;
        self.candidates.z = z;
        self.candidates.uniform = if all_uniform { uniform } else { None };
    }

    fn probe_uniform_anchor(&mut self, samplers: &mut Samplers) {
        self.candidates.anchor_probed = true;
        let mut uniform: Option<FluidStatus> = None;
        for &index in &self.candidates.index {
            if let Some(s) = self.statuses[index] {
                match uniform {
                    None => uniform = Some(s),
                    Some(u) if u != s => return,
                    _ => {}
                }
            }
        }
        for i in 0..CANDIDATES {
            let index = self.candidates.index[i];
            if self.statuses[index].is_some() {
                continue;
            }
            let s = self.status(samplers, index);
            match uniform {
                None => uniform = Some(s),
                Some(u) if u != s => return,
                _ => {}
            }
        }
        self.candidates.uniform = uniform;
    }

    #[inline(never)]
    fn compute_near_aquifers_run(
        &mut self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        density: f64,
    ) -> (Option<BlockState>, i32, FluidStatus) {
        const EMPTY_STATUS: FluidStatus = FluidStatus { level: i32::MIN, fluid: BlockState::AIR };
        self.prepare_candidates(x, y, z);
        if self.candidates.uniform.is_none() && !self.candidates.anchor_probed {
            self.candidates.anchor_hits += 1;
            if self.candidates.anchor_hits >= UNIFORM_PROBE_HITS {
                self.probe_uniform_anchor(samplers);
            }
        }
        if let Some(status) = self.candidates.uniform
            && let Some(fluid_state) = self.uniform_block([x, y, z], status)
        {
            self.should_schedule_fluid_update = false;
            return (Some(fluid_state), i32::MIN, EMPTY_STATUS);
        }
        let (keys12, k0, k1) = self.candidates.rank_keys(y);
        let d0 = (k0 >> 4) as i32;
        let d1 = (k1 >> 4) as i32;
        let best_order = CandidateCache::order_of(k0);
        let c0 = self.candidates.index[best_order];
        let c1 = self.candidates.index_of(k1);
        let status1 = self.status(samplers, c0);
        let diff12 = d1.wrapping_sub(d0);
        let fluid_state = status1.at(y);
        if diff12 >= SIMILARITY_ZERO_DIFF {
            if diff12 > FLOWING_UPDATE_DIFF {
                self.should_schedule_fluid_update = false;
                let dy_up = self.candidates.max_y - self.candidates.y[best_order];
                let run_end = if dy_up <= 0 {
                    self.candidates.y_max
                } else {
                    y.saturating_add((diff12 - (FLOWING_UPDATE_DIFF + 1)) / (2 * dy_up)).min(self.candidates.y_max)
                };
                return (Some(fluid_state), run_end, status1);
            }
            self.should_schedule_fluid_update = status1 != self.status(samplers, c1);
            return (Some(fluid_state), i32::MIN, EMPTY_STATUS);
        }
        if fluid_state.block() == self.picker.water
            && self.picker.compute_fluid(x, y - 1, z).at(y - 1).block() == self.picker.lava
        {
            self.should_schedule_fluid_update = true;
            return (Some(fluid_state), i32::MIN, EMPTY_STATUS);
        }
        let similarity12 = similarity(d0, d1);
        let mut barrier = f64::NAN;
        let status2 = self.status(samplers, c1);
        let barrier12 = similarity12 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status2);
        if density + barrier12 > 0.0 {
            self.should_schedule_fluid_update = false;
            return (None, i32::MIN, EMPTY_STATUS);
        }
        let k2 = CandidateCache::next_key(&keys12, k1);
        let d2 = (k2 >> 4) as i32;
        let c2 = self.candidates.index_of(k2);
        let status3 = self.status(samplers, c2);
        let diff13 = d2.wrapping_sub(d0);
        if diff13 < SIMILARITY_ZERO_DIFF {
            let similarity13 = similarity(d0, d2);
            let barrier13 =
                similarity12 * similarity13 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status3);
            if density + barrier13 > 0.0 {
                self.should_schedule_fluid_update = false;
                return (None, i32::MIN, EMPTY_STATUS);
            }
        }
        let diff23 = d2.wrapping_sub(d1);
        if diff23 < SIMILARITY_ZERO_DIFF {
            let similarity23 = similarity(d1, d2);
            let barrier23 =
                similarity12 * similarity23 * self.pressure(samplers, [x, y, z], &mut barrier, status2, status3);
            if density + barrier23 > 0.0 {
                self.should_schedule_fluid_update = false;
                return (None, i32::MIN, EMPTY_STATUS);
            }
        }
        let may_flow12 = status1 != status2;
        let may_flow23 = diff23 <= FLOWING_UPDATE_DIFF && status2 != status3;
        let may_flow13 = diff13 <= FLOWING_UPDATE_DIFF && status1 != status3;
        self.should_schedule_fluid_update = may_flow12
            || may_flow23
            || may_flow13
            || (diff13 <= FLOWING_UPDATE_DIFF && {
                let k3 = CandidateCache::next_key(&keys12, k2);
                let d3 = (k3 >> 4) as i32;
                let c3 = self.candidates.index_of(k3);
                d3.wrapping_sub(d0) <= FLOWING_UPDATE_DIFF && status1 != self.status(samplers, c3)
            });
        (Some(fluid_state), i32::MIN, EMPTY_STATUS)
    }

    fn location(&mut self, index: usize, [x, y, z]: [i32; 3]) -> i64 {
        let known = self.locations[index];
        if known != i64::MAX {
            return known;
        }
        let location = match &self.random {
            Positional::Xoroshiro(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
            Positional::Legacy(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
        };
        self.locations[index] = location;
        location
    }

    fn status(&mut self, samplers: &mut Samplers, index: usize) -> FluidStatus {
        if let Some(status) = self.statuses[index] {
            return status;
        }
        let location = self.locations[index];
        let status = self.compute_fluid(
            samplers,
            [block_key_x(location), block_key_y(location), block_key_z(location)],
        );
        self.statuses[index] = Some(status);
        status
    }

    fn pressure(
        &self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        barrier: &mut f64,
        closest1: FluidStatus,
        closest2: FluidStatus,
    ) -> f64 {
        let lava = self.picker.lava;
        let water = self.picker.water;
        let type1 = closest1.at(y).block();
        let type2 = closest2.at(y).block();
        if (type1 == lava && type2 == water) || (type1 == water && type2 == lava) {
            return 2.0;
        }
        let fluid_y_diff = closest1.level.wrapping_sub(closest2.level).wrapping_abs();
        if fluid_y_diff == 0 {
            return 0.0;
        }
        let average_fluid_y = 0.5 * f64::from(closest1.level.wrapping_add(closest2.level));
        let above_average = f64::from(y) + 0.5 - average_fluid_y;
        let base_value = f64::from(fluid_y_diff) / 2.0;
        let towards_middle = base_value - above_average.abs();
        let gradient = if above_average > 0.0 {
            let center = 0.0 + towards_middle;
            if center > 0.0 { center / 1.5 } else { center / 2.5 }
        } else {
            let center = 3.0 + towards_middle;
            if center > 0.0 { center / 3.0 } else { center / 10.0 }
        };
        let noise = if gradient < -2.0 || gradient > 2.0 {
            0.0
        } else {
            if barrier.is_nan() {
                *barrier = f64::from(samplers.sample(self.functions[BARRIER], x, y, z));
            }
            *barrier
        };
        2.0 * (noise + gradient)
    }
}

#[inline(always)]
fn top2_4(a: u32, b: u32, c: u32, d: u32) -> (u32, u32) {
    let (ab0, ab1) = (a.min(b), a.max(b));
    let (cd0, cd1) = (c.min(d), c.max(d));
    (ab0.min(cd0), ab0.max(cd0).min(ab1).min(cd1))
}

#[inline(always)]
fn merge2((a0, a1): (u32, u32), (b0, b1): (u32, u32)) -> (u32, u32) {
    (a0.min(b0), a0.max(b0).min(a1).min(b1))
}

fn pick_location(random: &mut impl RandomSource, [x, y, z]: [i32; 3]) -> i64 {
    let block_x = from_grid_x(x, random.next_int_bounded(X_RANGE));
    let block_y = from_grid_y(y, random.next_int_bounded(Y_RANGE));
    let block_z = from_grid_x(z, random.next_int_bounded(Z_RANGE));
    block_key(block_x, block_y, block_z)
}

fn similarity(distance1: i32, distance2: i32) -> f64 {
    1.0 - f64::from(distance2.wrapping_sub(distance1)) / 25.0
}

fn grid_x(block: i32) -> i32 {
    block >> 4
}

fn from_grid_x(grid: i32, offset: i32) -> i32 {
    grid.wrapping_shl(4).wrapping_add(offset)
}

fn grid_y(block: i32) -> i32 {
    block.div_euclid(Y_SPACING)
}

fn from_grid_y(grid: i32, offset: i32) -> i32 {
    grid.wrapping_mul(Y_SPACING).wrapping_add(offset)
}
