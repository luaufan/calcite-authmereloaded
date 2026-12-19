use std::sync::OnceLock;

use calcite_worldgen::{ContextSampler, Volume};

use crate::definition::{Projection, TerrainAdjustment, structures};
use crate::generate::StructureStart;
use crate::geometry::BoundingBox;
use crate::jigsaw::projection;
use crate::piece::PieceData;
use crate::references::References;

const KERNEL_RADIUS: i32 = 12;
const KERNEL_SIZE: i32 = 24;
const KERNEL_LEN: usize = (KERNEL_SIZE * KERNEL_SIZE * KERNEL_SIZE) as usize;
const AFFECTED_MARGIN: i32 = 24;
const RIGID_BEARD_WEIGHT: f32 = 0.8;
const JUNCTION_BEARD_WEIGHT: f32 = 0.4;
const MAX_BURY_DISTANCE_SQUARED: f32 = 36.0;
const MAX_BURY_DISTANCE: f32 = 6.0;
const INVERSE_SQRT_MAGIC: i64 = 6_910_469_410_427_058_090;

struct Rigid {
    bb: BoundingBox,
    adjustment: TerrainAdjustment,
    ground_level_delta: i32,
}

#[derive(Default)]
pub struct Beardifier {
    rigids: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
    affected: Option<BoundingBox>,
}

impl Beardifier {
    pub fn for_structures_in_chunk<'s>(
        chunk: [i32; 2],
        references: &References,
        mut start_of: impl FnMut(usize, [i32; 2]) -> Option<&'s StructureStart>,
    ) -> Beardifier {
        let [min_x, min_z] = [chunk[0] << 4, chunk[1] << 4];
        let mut beardifier = Beardifier::default();
        let mut covered: Option<BoundingBox> = None;
        let mut include = |bb: &BoundingBox| match &mut covered {
            Some(covered) => covered.encapsulate(bb),
            None => covered = Some(*bb),
        };
        for (structure, sources) in references.structures() {
            let adjustment = structures()[structure].terrain_adaptation;
            if adjustment == TerrainAdjustment::None {
                continue;
            }
            for source in sources {
                let Some(start) = start_of(structure, source) else {
                    continue;
                };
                for piece in &start.pieces {
                    if !piece.bb.intersects_xz(
                        min_x - KERNEL_RADIUS,
                        min_z - KERNEL_RADIUS,
                        min_x + 15 + KERNEL_RADIUS,
                        min_z + 15 + KERNEL_RADIUS,
                    ) {
                        continue;
                    }
                    let PieceData::Jigsaw(jigsaw) = &piece.data else {
                        beardifier.rigids.push(Rigid { bb: piece.bb, adjustment, ground_level_delta: 0 });
                        include(&piece.bb);
                        continue;
                    };
                    if projection(jigsaw.element) == Projection::Rigid {
                        beardifier.rigids.push(Rigid {
                            bb: piece.bb,
                            adjustment,
                            ground_level_delta: jigsaw.ground_level_delta,
                        });
                        include(&piece.bb);
                    }
                    for junction in &jigsaw.junctions {
                        let [x, z] = [junction.source_x, junction.source_z];
                        if x > min_x - KERNEL_RADIUS
                            && z > min_z - KERNEL_RADIUS
                            && x < min_x + 15 + KERNEL_RADIUS
                            && z < min_z + 15 + KERNEL_RADIUS
                        {
                            let position = [x, junction.source_ground_y, z];
                            beardifier.junctions.push(position);
                            include(&BoundingBox::at(position));
                        }
                    }
                }
            }
        }
        beardifier.affected = covered.map(|covered| covered.inflated_by(AFFECTED_MARGIN));
        beardifier
    }

    pub fn is_empty(&self) -> bool {
        self.affected.is_none()
    }

    pub fn sizes(&self) -> [usize; 2] {
        [self.rigids.len(), self.junctions.len()]
    }

    fn sample_unchecked(&self, x: i32, y: i32, z: i32) -> f32 {
        let kernel = kernel();
        let mut value = 0.0f32;
        for rigid in &self.rigids {
            let bb = &rigid.bb;
            let dx = 0.max(bb.min_x.wrapping_sub(x).max(x.wrapping_sub(bb.max_x)));
            let dz = 0.max(bb.min_z.wrapping_sub(z).max(z.wrapping_sub(bb.max_z)));
            let ground_y = bb.min_y.wrapping_add(rigid.ground_level_delta);
            let dy_to_ground = y.wrapping_sub(ground_y);
            value += match rigid.adjustment {
                TerrainAdjustment::None => 0.0,
                TerrainAdjustment::Bury => bury(dx as f32, dy_to_ground as f32 / 2.0, dz as f32),
                TerrainAdjustment::BeardThin => beard(kernel, dx, dy_to_ground, dz, dy_to_ground) * RIGID_BEARD_WEIGHT,
                TerrainAdjustment::BeardBox => {
                    let dy = 0.max(ground_y.wrapping_sub(y).max(y.wrapping_sub(bb.max_y)));
                    beard(kernel, dx, dy, dz, dy_to_ground) * RIGID_BEARD_WEIGHT
                }
                TerrainAdjustment::Encapsulate => {
                    let dy = 0.max(bb.min_y.wrapping_sub(y).max(y.wrapping_sub(bb.max_y)));
                    bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * RIGID_BEARD_WEIGHT
                }
            };
        }
        for &[junction_x, ground_y, junction_z] in &self.junctions {
            let dx = x.wrapping_sub(junction_x);
            let dy = y.wrapping_sub(ground_y);
            let dz = z.wrapping_sub(junction_z);
            value += beard(kernel, dx, dy, dz, dy) * JUNCTION_BEARD_WEIGHT;
        }
        value
    }
}

impl ContextSampler for Beardifier {
    fn sample(&self, x: i32, y: i32, z: i32) -> f32 {
        match &self.affected {
            Some(affected) if affected.is_inside([x, y, z]) => self.sample_unchecked(x, y, z),
            _ => 0.0,
        }
    }

    fn is_zero_in(&self, volume: &Volume) -> bool {
        self.affected.as_ref().is_none_or(|affected| !affected.intersects(&covered_by(volume)))
    }

    fn sample_volume(&self, out: &mut [f32], volume: &Volume) {
        out.fill(0.0);
        let Some(affected) = &self.affected else {
            return;
        };
        if !affected.intersects(&covered_by(volume)) {
            return;
        }
        let kernel = kernel();
        let first_in = |min: i32, start: i32, step: i32| {
            if min <= start { 0 } else { (min - start + step - 1).div_euclid(step) }
        };
        let last_in = |max: i32, start: i32, step: i32, size: i32| {
            (size - 1).min(max.wrapping_sub(start).div_euclid(step))
        };
        for rigid in &self.rigids {
            let bb = &rigid.bb;
            let ground_y = bb.min_y.wrapping_add(rigid.ground_level_delta);
            let (xz_margin, min_block_y, max_block_y) = match rigid.adjustment {
                TerrainAdjustment::None => continue,
                TerrainAdjustment::Bury => (5, ground_y - 11, ground_y + 11),
                TerrainAdjustment::BeardThin => (11, ground_y - 12, ground_y + 11),
                TerrainAdjustment::BeardBox => (11, ground_y - 11, bb.max_y + 11),
                TerrainAdjustment::Encapsulate => (11, bb.min_y - 11, bb.max_y + 11),
            };
            let min_x = first_in((bb.min_x - xz_margin).max(affected.min_x), volume.min_x, volume.step_x);
            let max_x = last_in((bb.max_x + xz_margin).min(affected.max_x), volume.min_x, volume.step_x, volume.size_x);
            if min_x > max_x {
                continue;
            }
            let min_z = first_in((bb.min_z - xz_margin).max(affected.min_z), volume.min_z, volume.step_z);
            let max_z = last_in((bb.max_z + xz_margin).min(affected.max_z), volume.min_z, volume.step_z, volume.size_z);
            if min_z > max_z {
                continue;
            }
            let min_y = first_in(min_block_y.max(affected.min_y), volume.min_y, volume.step_y);
            let max_y = last_in(max_block_y.min(affected.max_y), volume.min_y, volume.step_y, volume.size_y);
            if min_y > max_y {
                continue;
            }
            match rigid.adjustment {
                TerrainAdjustment::None => {}
                TerrainAdjustment::Bury => {
                    for x in min_x..=max_x {
                        let block_x = volume.block_x(x);
                        let dx = 0.max(bb.min_x.wrapping_sub(block_x).max(block_x.wrapping_sub(bb.max_x)));
                        let dx_sq = dx as f32 * dx as f32;
                        for z in min_z..=max_z {
                            let block_z = volume.block_z(z);
                            let dz = 0.max(bb.min_z.wrapping_sub(block_z).max(block_z.wrapping_sub(bb.max_z)));
                            let dz_sq = dz as f32 * dz as f32;
                            if dx_sq + dz_sq >= MAX_BURY_DISTANCE_SQUARED {
                                continue;
                            }
                            for y in min_y..=max_y {
                                let dy = volume.block_y(y).wrapping_sub(ground_y) as f32 / 2.0;
                                let distance_squared = dx_sq + dy * dy + dz_sq;
                                if distance_squared < MAX_BURY_DISTANCE_SQUARED {
                                    out[volume.index(x, y, z)] += 1.0 - distance_squared.sqrt() / MAX_BURY_DISTANCE;
                                }
                            }
                        }
                    }
                }
                TerrainAdjustment::BeardThin => {
                    for x in min_x..=max_x {
                        let block_x = volume.block_x(x);
                        let dx = 0.max(bb.min_x.wrapping_sub(block_x).max(block_x.wrapping_sub(bb.max_x)));
                        let xi = dx.wrapping_add(KERNEL_RADIUS);
                        if !in_kernel(xi) {
                            continue;
                        }
                        let dx_sq = dx as f32 * dx as f32;
                        for z in min_z..=max_z {
                            let block_z = volume.block_z(z);
                            let dz = 0.max(bb.min_z.wrapping_sub(block_z).max(block_z.wrapping_sub(bb.max_z)));
                            let zi = dz.wrapping_add(KERNEL_RADIUS);
                            if !in_kernel(zi) {
                                continue;
                            }
                            let dz_sq = dz as f32 * dz as f32;
                            let kernel_col = &kernel[((zi * KERNEL_SIZE + xi) * KERNEL_SIZE) as usize..];
                            for y in min_y..=max_y {
                                let dy_to_ground = volume.block_y(y).wrapping_sub(ground_y);
                                let yi = dy_to_ground.wrapping_add(KERNEL_RADIUS);
                                if in_kernel(yi) {
                                    let dy_with_offset = dy_to_ground as f32 + 0.5;
                                    let distance_squared = dx_sq + dy_with_offset * dy_with_offset + dz_sq;
                                    let value = -dy_with_offset * fast_inv_sqrt(f64::from(distance_squared / 2.0)) as f32 / 2.0;
                                    out[volume.index(x, y, z)] += (value * kernel_col[yi as usize]) * RIGID_BEARD_WEIGHT;
                                }
                            }
                        }
                    }
                }
                TerrainAdjustment::BeardBox => {
                    for x in min_x..=max_x {
                        let block_x = volume.block_x(x);
                        let dx = 0.max(bb.min_x.wrapping_sub(block_x).max(block_x.wrapping_sub(bb.max_x)));
                        let xi = dx.wrapping_add(KERNEL_RADIUS);
                        if !in_kernel(xi) {
                            continue;
                        }
                        let dx_sq = dx as f32 * dx as f32;
                        for z in min_z..=max_z {
                            let block_z = volume.block_z(z);
                            let dz = 0.max(bb.min_z.wrapping_sub(block_z).max(block_z.wrapping_sub(bb.max_z)));
                            let zi = dz.wrapping_add(KERNEL_RADIUS);
                            if !in_kernel(zi) {
                                continue;
                            }
                            let dz_sq = dz as f32 * dz as f32;
                            let kernel_col = &kernel[((zi * KERNEL_SIZE + xi) * KERNEL_SIZE) as usize..];
                            for y in min_y..=max_y {
                                let block_y = volume.block_y(y);
                                let dy = 0.max(ground_y.wrapping_sub(block_y).max(block_y.wrapping_sub(bb.max_y)));
                                let yi = dy.wrapping_add(KERNEL_RADIUS);
                                if in_kernel(yi) {
                                    let dy_to_ground = block_y.wrapping_sub(ground_y);
                                    let dy_with_offset = dy_to_ground as f32 + 0.5;
                                    let distance_squared = dx_sq + dy_with_offset * dy_with_offset + dz_sq;
                                    let value = -dy_with_offset * fast_inv_sqrt(f64::from(distance_squared / 2.0)) as f32 / 2.0;
                                    out[volume.index(x, y, z)] += (value * kernel_col[yi as usize]) * RIGID_BEARD_WEIGHT;
                                }
                            }
                        }
                    }
                }
                TerrainAdjustment::Encapsulate => {
                    for x in min_x..=max_x {
                        let block_x = volume.block_x(x);
                        let dx = 0.max(bb.min_x.wrapping_sub(block_x).max(block_x.wrapping_sub(bb.max_x))) as f32 / 2.0;
                        let dx_sq = dx * dx;
                        for z in min_z..=max_z {
                            let block_z = volume.block_z(z);
                            let dz = 0.max(bb.min_z.wrapping_sub(block_z).max(block_z.wrapping_sub(bb.max_z))) as f32 / 2.0;
                            let dz_sq = dz * dz;
                            if dx_sq + dz_sq >= MAX_BURY_DISTANCE_SQUARED {
                                continue;
                            }
                            for y in min_y..=max_y {
                                let block_y = volume.block_y(y);
                                let dy = 0.max(bb.min_y.wrapping_sub(block_y).max(block_y.wrapping_sub(bb.max_y))) as f32 / 2.0;
                                let distance_squared = dx_sq + dy * dy + dz_sq;
                                if distance_squared < MAX_BURY_DISTANCE_SQUARED {
                                    out[volume.index(x, y, z)] += (1.0 - distance_squared.sqrt() / MAX_BURY_DISTANCE) * RIGID_BEARD_WEIGHT;
                                }
                            }
                        }
                    }
                }
            }
        }
        for &[junction_x, ground_y, junction_z] in &self.junctions {
            let min_x = first_in((junction_x - KERNEL_RADIUS).max(affected.min_x), volume.min_x, volume.step_x);
            let max_x = last_in((junction_x + KERNEL_RADIUS - 1).min(affected.max_x), volume.min_x, volume.step_x, volume.size_x);
            if min_x > max_x {
                continue;
            }
            let min_z = first_in((junction_z - KERNEL_RADIUS).max(affected.min_z), volume.min_z, volume.step_z);
            let max_z = last_in((junction_z + KERNEL_RADIUS - 1).min(affected.max_z), volume.min_z, volume.step_z, volume.size_z);
            if min_z > max_z {
                continue;
            }
            let min_y = first_in((ground_y - KERNEL_RADIUS).max(affected.min_y), volume.min_y, volume.step_y);
            let max_y = last_in((ground_y + KERNEL_RADIUS - 1).min(affected.max_y), volume.min_y, volume.step_y, volume.size_y);
            if min_y > max_y {
                continue;
            }
            for x in min_x..=max_x {
                let dx = volume.block_x(x).wrapping_sub(junction_x);
                let xi = dx.wrapping_add(KERNEL_RADIUS);
                if !in_kernel(xi) {
                    continue;
                }
                let dx_sq = dx as f32 * dx as f32;
                for z in min_z..=max_z {
                    let dz = volume.block_z(z).wrapping_sub(junction_z);
                    let zi = dz.wrapping_add(KERNEL_RADIUS);
                    if !in_kernel(zi) {
                        continue;
                    }
                    let dz_sq = dz as f32 * dz as f32;
                    let kernel_col = &kernel[((zi * KERNEL_SIZE + xi) * KERNEL_SIZE) as usize..];
                    for y in min_y..=max_y {
                        let dy = volume.block_y(y).wrapping_sub(ground_y);
                        let yi = dy.wrapping_add(KERNEL_RADIUS);
                        if in_kernel(yi) {
                            let dy_with_offset = dy as f32 + 0.5;
                            let distance_squared = dx_sq + dy_with_offset * dy_with_offset + dz_sq;
                            let value = -dy_with_offset * fast_inv_sqrt(f64::from(distance_squared / 2.0)) as f32 / 2.0;
                            out[volume.index(x, y, z)] += (value * kernel_col[yi as usize]) * JUNCTION_BEARD_WEIGHT;
                        }
                    }
                }
            }
        }
    }
}

fn covered_by(volume: &Volume) -> BoundingBox {
    BoundingBox::new(volume.min_x, volume.min_y, volume.min_z, volume.max_x(), volume.max_y(), volume.max_z())
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let distance_squared = dx * dx + dy * dy + dz * dz;
    if distance_squared >= MAX_BURY_DISTANCE_SQUARED {
        0.0
    } else {
        1.0 - distance_squared.sqrt() / MAX_BURY_DISTANCE
    }
}

fn beard(kernel: &[f32; KERNEL_LEN], dx: i32, dy: i32, dz: i32, y_to_ground: i32) -> f32 {
    let [xi, yi, zi] = [dx, dy, dz].map(|delta| delta.wrapping_add(KERNEL_RADIUS));
    if !(in_kernel(xi) && in_kernel(yi) && in_kernel(zi)) {
        return 0.0;
    }
    let dy_with_offset = y_to_ground as f32 + 0.5;
    let distance_squared = dx as f32 * dx as f32 + dy_with_offset * dy_with_offset + dz as f32 * dz as f32;
    let value = -dy_with_offset * fast_inv_sqrt(f64::from(distance_squared / 2.0)) as f32 / 2.0;
    value * kernel[kernel_index(xi, yi, zi)]
}

fn in_kernel(index: i32) -> bool {
    (0..KERNEL_SIZE).contains(&index)
}

fn kernel_index(xi: i32, yi: i32, zi: i32) -> usize {
    ((zi * KERNEL_SIZE + xi) * KERNEL_SIZE + yi) as usize
}

fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let estimate = f64::from_bits(INVERSE_SQRT_MAGIC.wrapping_sub((x.to_bits() as i64) >> 1) as u64);
    estimate * (1.5 - half * estimate * estimate)
}

pub fn kernel() -> &'static [f32; KERNEL_LEN] {
    static KERNEL: OnceLock<Box<[f32; KERNEL_LEN]>> = OnceLock::new();
    KERNEL.get_or_init(|| {
        let mut kernel = Box::new([0.0f32; KERNEL_LEN]);
        for zi in 0..KERNEL_SIZE {
            for xi in 0..KERNEL_SIZE {
                for yi in 0..KERNEL_SIZE {
                    let [dx, dy, dz] = [f64::from(xi - KERNEL_RADIUS), f64::from(yi - KERNEL_RADIUS) + 0.5, f64::from(zi - KERNEL_RADIUS)];
                    let distance_squared = dx * dx + dy * dy + dz * dz;
                    kernel[kernel_index(xi, yi, zi)] = calcite_math::pow(std::f64::consts::E, -distance_squared / 16.0) as f32;
                }
            }
        }
        kernel
    })
}
