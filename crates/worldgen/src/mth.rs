#[inline(always)]
pub fn floor(value: f64) -> i32 {
    let truncated = value as i32;
    if value < f64::from(truncated) {
        truncated.saturating_sub(1)
    } else {
        truncated
    }
}

#[inline(always)]
pub fn floor_f32(value: f32) -> i32 {
    floor(f64::from(value))
}

#[inline(always)]
pub fn sqrt(value: f32) -> f32 {
    f64::from(value).sqrt() as f32
}

#[inline(always)]
pub fn smoothstep(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

#[inline(always)]
pub fn lerp(alpha: f32, from: f32, to: f32) -> f32 {
    from + alpha * (to - from)
}

#[inline(always)]
pub fn lerp2(alpha1: f32, alpha2: f32, x00: f32, x10: f32, x01: f32, x11: f32) -> f32 {
    lerp(alpha2, lerp(alpha1, x00, x10), lerp(alpha1, x01, x11))
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub fn lerp3(
    alpha1: f32,
    alpha2: f32,
    alpha3: f32,
    x000: f32,
    x100: f32,
    x010: f32,
    x110: f32,
    x001: f32,
    x101: f32,
    x011: f32,
    x111: f32,
) -> f32 {
    lerp(
        alpha3,
        lerp2(alpha1, alpha2, x000, x100, x010, x110),
        lerp2(alpha1, alpha2, x001, x101, x011, x111),
    )
}

pub fn pow2(exponent: i32) -> f64 {
    assert!((-1022..=1023).contains(&exponent), "2^{exponent} is not a normal double");
    f64::from_bits(((1023 + exponent) as u64) << 52)
}

pub fn block_key(x: i32, y: i32, z: i32) -> i64 {
    let horizontal = (1i64 << 26) - 1;
    let vertical = (1i64 << 12) - 1;
    ((i64::from(x) & horizontal) << 38) | (i64::from(y) & vertical) | ((i64::from(z) & horizontal) << 12)
}

pub fn kahan_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut high = 0.0f64;
    let mut low = 0.0f64;
    let mut simple = 0.0f64;
    for value in values {
        let adjusted = value - low;
        let sum = high + adjusted;
        low = (sum - high) - adjusted;
        high = sum;
        simple += value;
    }
    let total = high - low;
    if total.is_nan() && simple.is_infinite() {
        simple
    } else {
        total
    }
}

pub fn inverse_lerp_f64(value: f64, from: f64, to: f64) -> f64 {
    (value - from) / (to - from)
}

pub fn lerp_f64(alpha: f64, from: f64, to: f64) -> f64 {
    from + alpha * (to - from)
}

pub fn clamped_lerp_f64(factor: f64, from: f64, to: f64) -> f64 {
    if factor < 0.0 {
        from
    } else if factor > 1.0 {
        to
    } else {
        lerp_f64(factor, from, to)
    }
}

pub fn map_f64(value: f64, from_min: f64, from_max: f64, to_min: f64, to_max: f64) -> f64 {
    lerp_f64(inverse_lerp_f64(value, from_min, from_max), to_min, to_max)
}

pub fn clamped_map_f64(value: f64, from_min: f64, from_max: f64, to_min: f64, to_max: f64) -> f64 {
    clamped_lerp_f64(inverse_lerp_f64(value, from_min, from_max), to_min, to_max)
}

pub fn quantize(value: f64, resolution: i32) -> i32 {
    floor(value / f64::from(resolution)).wrapping_mul(resolution)
}

pub fn block_key_x(key: i64) -> i32 {
    (key >> 38) as i32
}

pub fn block_key_y(key: i64) -> i32 {
    ((key << 52) >> 52) as i32
}

pub fn block_key_z(key: i64) -> i32 {
    ((key << 26) >> 38) as i32
}

pub fn chunk_key(x: i32, z: i32) -> i64 {
    i64::from(x as u32) | (i64::from(z as u32) << 32)
}
