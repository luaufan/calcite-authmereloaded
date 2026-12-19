use crate::mth::{floor, lerp3, smoothstep};
use crate::noise::gradient::{GradientNoise, grad_dot, wrap};

const SMEAR_EPSILON: f64 = 1.0e-7f32 as f64;

impl GradientNoise {
    #[inline]
    pub fn perlin(&self, x: f64, y: f64, z: f64) -> f32 {
        let x = wrap(x) + self.offset_x;
        let y = wrap(y) + self.offset_y;
        let z = wrap(z) + self.offset_z;
        let floor_x = floor(x);
        let floor_y = floor(y);
        let floor_z = floor(z);
        let relative_x = (x - f64::from(floor_x)) as f32;
        let relative_y = (y - f64::from(floor_y)) as f32;
        let relative_z = (z - f64::from(floor_z)) as f32;
        self.sample_and_lerp(
            [floor_x, floor_y, floor_z],
            [relative_x, relative_y, relative_z],
            relative_y,
        )
    }

    #[inline]
    pub fn smeared(&self, original_x: f64, original_y: f64, original_z: f64, fudge: f64) -> f32 {
        let x = wrap(original_x) + self.offset_x;
        let y = wrap(original_y) + self.offset_y;
        let z = wrap(original_z) + self.offset_z;
        let floor_x = floor(x);
        let floor_y = floor(y);
        let floor_z = floor(z);
        let relative_x = (x - f64::from(floor_x)) as f32;
        let relative_y = y - f64::from(floor_y);
        let relative_z = (z - f64::from(floor_z)) as f32;
        let fudged_y = (relative_y - fudge_y(original_y, relative_y, fudge)) as f32;
        self.sample_and_lerp(
            [floor_x, floor_y, floor_z],
            [relative_x, fudged_y, relative_z],
            relative_y as f32,
        )
    }

    #[inline]
    pub fn perlin_y0(&self, x: f64, z: f64) -> f32 {
        let x = wrap(x) + self.offset_x;
        let z = wrap(z) + self.offset_z;
        let floor_x = floor(x);
        let floor_z = floor(z);
        let relative_x = (x - f64::from(floor_x)) as f32;
        let relative_z = (z - f64::from(floor_z)) as f32;
        self.sample_and_lerp_alpha_y(
            [floor_x, self.floor_y0, floor_z],
            [relative_x, self.relative_y0, relative_z],
            self.alpha_y0,
        )
    }

    #[inline(always)]
    fn sample_and_lerp(&self, cell: [i32; 3], relative: [f32; 3], original_relative_y: f32) -> f32 {
        self.sample_and_lerp_alpha_y(cell, relative, smoothstep(original_relative_y))
    }

    #[inline(always)]
    fn sample_and_lerp_alpha_y(&self, cell: [i32; 3], relative: [f32; 3], alpha_y: f32) -> f32 {
        let [x, y, z] = cell;
        let [rx, ry, rz] = relative;
        let x0 = self.permute(x);
        let x1 = self.permute(x.wrapping_add(1));
        let xy00 = self.permute(x0.wrapping_add(y));
        let xy01 = self.permute(x0.wrapping_add(y).wrapping_add(1));
        let xy10 = self.permute(x1.wrapping_add(y));
        let xy11 = self.permute(x1.wrapping_add(y).wrapping_add(1));
        let d000 = grad_dot(self.permute(xy00.wrapping_add(z)), rx, ry, rz);
        let d100 = grad_dot(self.permute(xy10.wrapping_add(z)), rx - 1.0, ry, rz);
        let d010 = grad_dot(self.permute(xy01.wrapping_add(z)), rx, ry - 1.0, rz);
        let d110 = grad_dot(self.permute(xy11.wrapping_add(z)), rx - 1.0, ry - 1.0, rz);
        let z1 = z.wrapping_add(1);
        let d001 = grad_dot(self.permute(xy00.wrapping_add(z1)), rx, ry, rz - 1.0);
        let d101 = grad_dot(self.permute(xy10.wrapping_add(z1)), rx - 1.0, ry, rz - 1.0);
        let d011 = grad_dot(self.permute(xy01.wrapping_add(z1)), rx, ry - 1.0, rz - 1.0);
        let d111 = grad_dot(self.permute(xy11.wrapping_add(z1)), rx - 1.0, ry - 1.0, rz - 1.0);
        lerp3(
            smoothstep(rx),
            alpha_y,
            smoothstep(rz),
            d000,
            d100,
            d010,
            d110,
            d001,
            d101,
            d011,
            d111,
        )
    }
}

pub(super) fn fudge_y(original_y: f64, relative_y: f64, fudge: f64) -> f64 {
    let limit = if original_y >= 0.0 && original_y < relative_y {
        original_y
    } else {
        relative_y
    };
    f64::from(floor(limit / fudge + SMEAR_EPSILON)) * fudge
}
