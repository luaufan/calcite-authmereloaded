use std::f64::consts::TAU;

use crate::climate::{parameter_distance, quantize};
use crate::context::SamplerContext;
use crate::random_state::{RandomState, SpawnBound};

const WIDE_RADIUS: f32 = 2048.0;
const WIDE_STEP: f32 = 512.0;
const NARROW_STEP: f32 = 32.0;
const FITNESS_SCALE: i64 = 2048 * 2048;

struct Candidate {
    position: [i32; 2],
    fitness: i64,
}

pub fn find_spawn_position(state: &RandomState) -> [i32; 2] {
    let target = state.spawn_target();
    let mut ctx = SamplerContext::cached();
    let mut best = candidate(target, state, &mut ctx, [0, 0]);
    radial_search(target, state, &mut ctx, &mut best, WIDE_RADIUS, WIDE_STEP);
    radial_search(target, state, &mut ctx, &mut best, WIDE_STEP, NARROW_STEP);
    best.position
}

fn radial_search(target: &[Vec<SpawnBound>], state: &RandomState, ctx: &mut SamplerContext, best: &mut Candidate, max_radius: f32, step: f32) {
    let mut angle = 0.0f32;
    let mut radius = step;
    let [origin_x, origin_z] = best.position;
    while radius <= max_radius {
        let x = origin_x.wrapping_add((calcite_math::sin(f64::from(angle)) * f64::from(radius)) as i32);
        let z = origin_z.wrapping_add((calcite_math::cos(f64::from(angle)) * f64::from(radius)) as i32);
        let found = candidate(target, state, ctx, [x, z]);
        if found.fitness < best.fitness {
            *best = found;
        }
        angle += step / radius;
        if f64::from(angle) > TAU {
            angle = 0.0;
            radius += step;
        }
    }
}

fn candidate(target: &[Vec<SpawnBound>], state: &RandomState, ctx: &mut SamplerContext, [x, z]: [i32; 2]) -> Candidate {
    let (quart_x, quart_z) = ((x >> 2) << 2, (z >> 2) << 2);
    let fitness = target
        .iter()
        .map(|point| point_fitness(point, state, ctx, quart_x, quart_z))
        .min()
        .unwrap_or(i64::MAX);
    let bias = i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z);
    Candidate { position: [x, z], fitness: fitness.wrapping_mul(FITNESS_SCALE).wrapping_add(bias) }
}

fn point_fitness(point: &[SpawnBound], state: &RandomState, ctx: &mut SamplerContext, x: i32, z: i32) -> i64 {
    point
        .iter()
        .map(|parameter| {
            let value = quantize(state.sample(ctx, parameter.function, x, 0, z));
            let distance = parameter_distance(&[parameter.min, parameter.max], value);
            distance.wrapping_mul(distance)
        })
        .fold(0i64, i64::wrapping_add)
}
