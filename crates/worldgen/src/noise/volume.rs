use crate::mth::{floor, lerp3, smoothstep};
use crate::noise::gradient::{GradientNoise, wrap};
use crate::noise::perlin::fudge_y;
use crate::volume::Volume;

const CORNERS: usize = 8;
const GRAD_Y: [f32; 16] = [
    1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0,
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0,
];

pub struct VolumePoints<'p> {
    pub volume: &'p Volume,
    pub mask: Option<&'p [bool]>,
}

#[derive(Default)]
pub struct NoiseScratch {
    xs: Vec<Coordinate>,
    zs: Vec<Coordinate>,
    alphas: Vec<f32>,
    gradients: Vec<f32>,
    runs: Vec<Run>,
    xy_perms: Vec<[i32; 4]>,
}

#[derive(Clone, Copy, Default)]
struct Coordinate {
    floor: i32,
    relative: f32,
    alpha: f32,
    hashes: [i32; 2],
}

#[derive(Clone, Copy)]
struct Run {
    start: usize,
    end: usize,
    floor_y: i32,
}

impl GradientNoise {
    pub fn add_perlin_volume(
        &self,
        out: &mut [f32],
        points: &VolumePoints,
        scale: [f64; 2],
        amplitude: f32,
        scratch: &mut NoiseScratch,
    ) {
        self.add_volume(out, points, scale, amplitude, None, scratch);
    }

    pub fn add_smeared_volume(
        &self,
        out: &mut [f32],
        points: &VolumePoints,
        scale: [f64; 2],
        amplitude: f32,
        fudge: f64,
        scratch: &mut NoiseScratch,
    ) {
        self.add_volume(out, points, scale, amplitude, Some(fudge), scratch);
    }

    fn add_volume(
        &self,
        out: &mut [f32],
        points: &VolumePoints,
        scale: [f64; 2],
        amplitude: f32,
        fudge: Option<f64>,
        scratch: &mut NoiseScratch,
    ) {
        let volume = points.volume;
        scratch.prepare(self, volume, scale, fudge);
        let size_y = volume.size_y as usize;
        let mut columns = out.chunks_exact_mut(size_y).enumerate();
        for x in 0..scratch.xs.len() {
            scratch.prepare_x(self, x);
            for z in 0..scratch.zs.len() {
                let Some((index, column)) = columns.next() else {
                    return;
                };
                let wanted = points.mask.map(|mask| &mask[index * size_y..(index + 1) * size_y]);
                if wanted.is_some_and(|w| !w.contains(&true)) {
                    continue;
                }
                scratch.add_runs(self, column, (&scratch.xs[x], &scratch.zs[z]), wanted, amplitude);
            }
        }
    }
}

#[inline(always)]
fn skipped(wanted: Option<&[bool]>, run: &Run) -> bool {
    wanted.is_some_and(|wanted| !wanted[run.start..run.end].contains(&true))
}

impl NoiseScratch {
    fn prepare(&mut self, noise: &GradientNoise, volume: &Volume, [xz_scale, y_scale]: [f64; 2], fudge: Option<f64>) {
        self.xs.clear();
        self.xs.extend((0..volume.size_x).map(|x| {
            let mut coordinate = coordinate(volume.block_x(x), xz_scale, noise.offset_x);
            coordinate.hashes = [noise.permute(coordinate.floor), noise.permute(coordinate.floor.wrapping_add(1))];
            coordinate
        }));
        self.zs.clear();
        self.zs.extend((0..volume.size_z).map(|z| coordinate(volume.block_z(z), xz_scale, noise.offset_z)));
        self.alphas.clear();
        self.gradients.clear();
        self.runs.clear();
        let size_y = volume.size_y as usize;
        self.alphas.reserve(size_y);
        self.gradients.reserve(size_y);
        for index in 0..size_y {
            let original_y = f64::from(volume.block_y(index as i32)) * y_scale;
            let y = wrap(original_y) + noise.offset_y;
            let floor_y = floor(y);
            let relative_y = y - f64::from(floor_y);
            self.alphas.push(smoothstep(relative_y as f32));
            self.gradients.push(match fudge {
                None => relative_y as f32,
                Some(fudge) => (relative_y - fudge_y(original_y, relative_y, fudge)) as f32,
            });
            match self.runs.last_mut() {
                Some(run) if run.floor_y == floor_y => run.end = index + 1,
                _ => self.runs.push(Run {
                    start: index,
                    end: index + 1,
                    floor_y,
                }),
            }
        }
    }

    fn prepare_x(&mut self, noise: &GradientNoise, x: usize) {
        let [x0, x1] = self.xs[x].hashes;
        self.xy_perms.clear();
        self.xy_perms.reserve(self.runs.len());
        for run in &self.runs {
            let fy = run.floor_y;
            let fy1 = fy.wrapping_add(1);
            self.xy_perms.push([
                noise.permute(x0.wrapping_add(fy)),
                noise.permute(x0.wrapping_add(fy1)),
                noise.permute(x1.wrapping_add(fy)),
                noise.permute(x1.wrapping_add(fy1)),
            ]);
        }
    }

    fn add_runs(
        &self,
        noise: &GradientNoise,
        column: &mut [f32],
        (x, z): (&Coordinate, &Coordinate),
        wanted: Option<&[bool]>,
        amplitude: f32,
    ) {
        let mut corners = Corners::default();
        let mut prev_y: Option<i32> = None;
        let ax = x.alpha;
        let az = z.alpha;
        let rx0 = x.relative;
        let rx1 = rx0 - 1.0;
        let rz0 = z.relative;
        let rz1 = rz0 - 1.0;
        let z0 = z.floor;
        let z1 = z0.wrapping_add(1);
        if self.runs.len() >= 2 {
            let dots = [
                dot_table(rx0, rz0),
                dot_table(rx1, rz0),
                dot_table(rx0, rz1),
                dot_table(rx1, rz1),
            ];
            let z_idx = [(z0 & 255) as usize, (z1 & 255) as usize];
            for (run, &[xy00, xy01, xy10, xy11]) in self.runs.iter().zip(&self.xy_perms) {
                if skipped(wanted, run) {
                    continue;
                }
                if prev_y.is_some_and(|py| py.wrapping_add(1) == run.floor_y) {
                    corners.step_y_from_tables(noise, &dots, z_idx, (xy01 as usize, xy11 as usize));
                } else {
                    corners.fill_from_tables(noise, &dots, z_idx, [xy00 as usize, xy01 as usize, xy10 as usize, xy11 as usize]);
                }
                prev_y = Some(run.floor_y);
                self.add_run_span(&corners, column, run, ax, az, amplitude);
            }
            return;
        }
        for (run, &[xy00, xy01, xy10, xy11]) in self.runs.iter().zip(&self.xy_perms) {
            if skipped(wanted, run) {
                continue;
            }
            if prev_y.is_some_and(|py| py.wrapping_add(1) == run.floor_y) {
                corners.step_y_with_xy(noise, (rx0, rx1, rz0, rz1), (z0, z1), (xy01, xy11));
            } else {
                corners.fill_with_xy(noise, (rx0, rx1, rz0, rz1), (z0, z1), [xy00, xy01, xy10, xy11]);
            }
            prev_y = Some(run.floor_y);
            self.add_run_span(&corners, column, run, ax, az, amplitude);
        }
    }

    #[inline(always)]
    fn add_run_span(&self, corners: &Corners, column: &mut [f32], run: &Run, ax: f32, az: f32, amplitude: f32) {
        if run.end - run.start == 1 {
            let idx = run.start;
            column[idx] += amplitude * corners.lerp([ax, self.alphas[idx], az], self.gradients[idx]);
            return;
        }
        let span = run.start..run.end;
        corners.add_span(&mut column[span.clone()], &self.alphas[span.clone()], &self.gradients[span], ax, az, amplitude);
    }
}

#[inline(always)]
fn dot_table(rx: f32, rz: f32) -> [f32; 16] {
    let mrx = -rx;
    let mrz = -rz;
    let z_mrx = 0.0 - rx;
    let z_mrz = 0.0 - rz;
    let px = rx + 0.0;
    let pz = rz + 0.0;
    [
        px,
        z_mrx,
        px,
        z_mrx,
        rx + rz,
        mrx + rz,
        rx + mrz,
        mrx + mrz,
        pz,
        pz,
        z_mrz,
        z_mrz,
        px,
        pz,
        z_mrx,
        z_mrz,
    ]
}

fn coordinate(block: i32, scale: f64, offset: f64) -> Coordinate {
    let value = wrap(f64::from(block) * scale) + offset;
    let floor = floor(value);
    let relative = (value - f64::from(floor)) as f32;
    Coordinate {
        floor,
        relative,
        alpha: smoothstep(relative),
        hashes: [0; 2],
    }
}

#[derive(Default)]
struct Corners {
    xz: [f32; CORNERS],
    y: [f32; CORNERS],
}

impl Corners {
    #[inline(always)]
    fn fill_from_tables(
        &mut self,
        noise: &GradientNoise,
        [dot00, dot10, dot01, dot11]: &[[f32; 16]; 4],
        [z0, z1]: [usize; 2],
        [xy00, xy01, xy10, xy11]: [usize; 4],
    ) {
        let h0 = noise.grad_index_sum(xy00, z0);
        let h1 = noise.grad_index_sum(xy10, z0);
        let h2 = noise.grad_index_sum(xy01, z0);
        let h3 = noise.grad_index_sum(xy11, z0);
        let h4 = noise.grad_index_sum(xy00, z1);
        let h5 = noise.grad_index_sum(xy10, z1);
        let h6 = noise.grad_index_sum(xy01, z1);
        let h7 = noise.grad_index_sum(xy11, z1);
        self.xz = [dot00[h0], dot10[h1], dot00[h2], dot10[h3], dot01[h4], dot11[h5], dot01[h6], dot11[h7]];
        self.y = [GRAD_Y[h0], GRAD_Y[h1], GRAD_Y[h2], GRAD_Y[h3], GRAD_Y[h4], GRAD_Y[h5], GRAD_Y[h6], GRAD_Y[h7]];
    }

    #[inline(always)]
    fn step_y_from_tables(
        &mut self,
        noise: &GradientNoise,
        [dot00, dot10, dot01, dot11]: &[[f32; 16]; 4],
        [z0, z1]: [usize; 2],
        (xy01, xy11): (usize, usize),
    ) {
        let h2 = noise.grad_index_sum(xy01, z0);
        let h3 = noise.grad_index_sum(xy11, z0);
        let h6 = noise.grad_index_sum(xy01, z1);
        let h7 = noise.grad_index_sum(xy11, z1);
        self.xz[0] = self.xz[2];
        self.xz[1] = self.xz[3];
        self.xz[2] = dot00[h2];
        self.xz[3] = dot10[h3];
        self.xz[4] = self.xz[6];
        self.xz[5] = self.xz[7];
        self.xz[6] = dot01[h6];
        self.xz[7] = dot11[h7];
        self.y[0] = self.y[2];
        self.y[1] = self.y[3];
        self.y[2] = GRAD_Y[h2];
        self.y[3] = GRAD_Y[h3];
        self.y[4] = self.y[6];
        self.y[5] = self.y[7];
        self.y[6] = GRAD_Y[h6];
        self.y[7] = GRAD_Y[h7];
    }

    #[inline(always)]
    fn fill_with_xy(
        &mut self,
        noise: &GradientNoise,
        (rx0, rx1, rz0, rz1): (f32, f32, f32, f32),
        (z0, z1): (i32, i32),
        [xy00, xy01, xy10, xy11]: [i32; 4],
    ) {
        let [gx0, gy0, gz0] = noise.gradient(xy00.wrapping_add(z0));
        let [gx1, gy1, gz1] = noise.gradient(xy10.wrapping_add(z0));
        let [gx2, gy2, gz2] = noise.gradient(xy01.wrapping_add(z0));
        let [gx3, gy3, gz3] = noise.gradient(xy11.wrapping_add(z0));
        let [gx4, gy4, gz4] = noise.gradient(xy00.wrapping_add(z1));
        let [gx5, gy5, gz5] = noise.gradient(xy10.wrapping_add(z1));
        let [gx6, gy6, gz6] = noise.gradient(xy01.wrapping_add(z1));
        let [gx7, gy7, gz7] = noise.gradient(xy11.wrapping_add(z1));
        self.xz = [
            gx0 * rx0 + gz0 * rz0,
            gx1 * rx1 + gz1 * rz0,
            gx2 * rx0 + gz2 * rz0,
            gx3 * rx1 + gz3 * rz0,
            gx4 * rx0 + gz4 * rz1,
            gx5 * rx1 + gz5 * rz1,
            gx6 * rx0 + gz6 * rz1,
            gx7 * rx1 + gz7 * rz1,
        ];
        self.y = [gy0, gy1, gy2, gy3, gy4, gy5, gy6, gy7];
    }

    #[inline(always)]
    fn step_y_with_xy(
        &mut self,
        noise: &GradientNoise,
        (rx0, rx1, rz0, rz1): (f32, f32, f32, f32),
        (z0, z1): (i32, i32),
        (xy01, xy11): (i32, i32),
    ) {
        let [gx2, gy2, gz2] = noise.gradient(xy01.wrapping_add(z0));
        let [gx3, gy3, gz3] = noise.gradient(xy11.wrapping_add(z0));
        let [gx6, gy6, gz6] = noise.gradient(xy01.wrapping_add(z1));
        let [gx7, gy7, gz7] = noise.gradient(xy11.wrapping_add(z1));
        self.xz[0] = self.xz[2];
        self.xz[1] = self.xz[3];
        self.xz[2] = gx2 * rx0 + gz2 * rz0;
        self.xz[3] = gx3 * rx1 + gz3 * rz0;
        self.xz[4] = self.xz[6];
        self.xz[5] = self.xz[7];
        self.xz[6] = gx6 * rx0 + gz6 * rz1;
        self.xz[7] = gx7 * rx1 + gz7 * rz1;
        self.y[0] = self.y[2];
        self.y[1] = self.y[3];
        self.y[2] = gy2;
        self.y[3] = gy3;
        self.y[4] = self.y[6];
        self.y[5] = self.y[7];
        self.y[6] = gy6;
        self.y[7] = gy7;
    }

    #[inline(always)]
    fn add_span(&self, dst: &mut [f32], alphas: &[f32], grads: &[f32], ax: f32, az: f32, amplitude: f32) {
        let mut dst_chunks = dst.chunks_exact_mut(4);
        let mut a_chunks = alphas.chunks_exact(4);
        let mut g_chunks = grads.chunks_exact(4);
        let [xz0, xz1, xz2, xz3, xz4, xz5, xz6, xz7] = self.xz;
        let [y0, y1, y2, y3, y4, y5, y6, y7] = self.y;
        for ((d, a), g) in (&mut dst_chunks).zip(&mut a_chunks).zip(&mut g_chunks) {
            let mut res = [0.0f32; 4];
            for k in 0..4 {
                let below = g[k];
                let above = below - 1.0;
                let ay = a[k];
                let c0 = xz0 + y0 * below;
                let c1 = xz1 + y1 * below;
                let c2 = xz2 + y2 * above;
                let c3 = xz3 + y3 * above;
                let c4 = xz4 + y4 * below;
                let c5 = xz5 + y5 * below;
                let c6 = xz6 + y6 * above;
                let c7 = xz7 + y7 * above;
                let x00 = c0 + ax * (c1 - c0);
                let x10 = c2 + ax * (c3 - c2);
                let x01 = c4 + ax * (c5 - c4);
                let x11 = c6 + ax * (c7 - c6);
                let l0 = x00 + ay * (x10 - x00);
                let l1 = x01 + ay * (x11 - x01);
                res[k] = amplitude * (l0 + az * (l1 - l0));
            }
            for k in 0..4 {
                d[k] += res[k];
            }
        }
        for ((d, &a), &g) in dst_chunks.into_remainder().iter_mut().zip(a_chunks.remainder()).zip(g_chunks.remainder()) {
            *d += amplitude * self.lerp([ax, a, az], g);
        }
    }

    #[inline(always)]
    fn lerp(&self, [alpha_x, alpha_y, alpha_z]: [f32; 3], relative_y: f32) -> f32 {
        let below = relative_y;
        let above = relative_y - 1.0;
        lerp3(
            alpha_x,
            alpha_y,
            alpha_z,
            self.xz[0] + self.y[0] * below,
            self.xz[1] + self.y[1] * below,
            self.xz[2] + self.y[2] * above,
            self.xz[3] + self.y[3] * above,
            self.xz[4] + self.y[4] * below,
            self.xz[5] + self.y[5] * below,
            self.xz[6] + self.y[6] * above,
            self.xz[7] + self.y[7] * above,
        )
    }
}
