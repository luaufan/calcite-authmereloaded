mod int_provider;
mod legacy;
mod seed;
mod unique;
mod xoroshiro;

pub use int_provider::{IntProvider, pick_weighted};
pub use legacy::{LegacyPositionalRandomFactory, LegacyRandom};
pub use seed::{
    GOLDEN_RATIO_64, SILVER_RATIO_64, Seed128, mix_stafford13, position_seed, seed_from_hash_of,
    upgrade_seed_to_128bit, upgrade_seed_to_128bit_unmixed,
};
pub use unique::{seed_entity, seed_fixed, seeded_entities, shuffle_seed, unique_seed};
pub use xoroshiro::{XoroshiroPositionalRandomFactory, XoroshiroRandom};

pub trait RandomSource {
    type Positional: PositionalRandomFactory;

    fn fork(&mut self) -> Self
    where
        Self: Sized;
    fn fork_positional(&mut self) -> Self::Positional;
    fn set_seed(&mut self, seed: i64);
    fn next_int(&mut self) -> i32;
    fn next_int_bounded(&mut self, bound: i32) -> i32;
    fn next_long(&mut self) -> i64;
    fn next_boolean(&mut self) -> bool;
    fn next_float(&mut self) -> f32;
    fn next_double(&mut self) -> f64;
    fn next_gaussian(&mut self) -> f64;

    fn next_int_between_inclusive(&mut self, min: i32, max_inclusive: i32) -> i32 {
        self.next_int_bounded(max_inclusive.wrapping_sub(min).wrapping_add(1))
            .wrapping_add(min)
    }

    fn next_int_in_range(&mut self, origin: i32, bound: i32) -> i32 {
        assert!(origin < bound, "bound - origin is non positive");
        origin.wrapping_add(self.next_int_bounded(bound.wrapping_sub(origin)))
    }

    fn triangle(&mut self, mean: f64, spread: f64) -> f64 {
        let first = self.next_double();
        let second = self.next_double();
        mean + spread * (first - second)
    }

    fn triangle_f32(&mut self, mean: f32, spread: f32) -> f32 {
        let first = self.next_float();
        let second = self.next_float();
        mean + spread * (first - second)
    }

    fn consume_count(&mut self, rounds: i32) {
        for _ in 0..rounds {
            self.next_int();
        }
    }
}

pub trait PositionalRandomFactory {
    type Random: RandomSource;

    fn at(&self, x: i32, y: i32, z: i32) -> Self::Random;
    #[allow(clippy::wrong_self_convention)]
    fn from_hash_of(&self, name: &str) -> Self::Random;
    #[allow(clippy::wrong_self_convention)]
    fn from_seed(&self, seed: i64) -> Self::Random;
}

pub fn shuffle<T>(items: &mut [T], random: &mut impl RandomSource) {
    for size in (2..=items.len()).rev() {
        let swap_to = random.next_int_bounded(size as i32) as usize;
        items.swap(size - 1, swap_to);
    }
}

fn marsaglia_polar_pair(random: &mut impl RandomSource) -> (f64, f64) {
    loop {
        let x = 2.0 * random.next_double() - 1.0;
        let y = 2.0 * random.next_double() - 1.0;
        let radius_squared = x * x + y * y;
        if radius_squared < 1.0 && radius_squared != 0.0 {
            let multiplier = (-2.0 * calcite_math::log(radius_squared) / radius_squared).sqrt();
            return (x * multiplier, y * multiplier);
        }
    }
}
