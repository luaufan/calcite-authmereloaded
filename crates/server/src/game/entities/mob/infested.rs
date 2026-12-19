use calcite_data::effect_ids::INFESTED;
use calcite_random::{LegacyRandom, RandomSource};

use super::state;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::view_vector;

const SPAWN_CHANCE: f32 = 0.1;
const FEWEST: i32 = 1;
const MOST: i32 = 2;
const LAUNCH: f32 = 0.3;
const LAUNCH_LIFT: f32 = 1.5;
const SPREAD_LOW: f32 = -std::f32::consts::FRAC_PI_2;
const SPREAD_HIGH: f32 = std::f32::consts::FRAC_PI_2;

pub type Launch = ([f64; 3], [f64; 3]);

pub fn hurt(entity: &mut Entity, difficulty: u8, effects: &mut Vec<Effect>) {
    if !state(entity).is_some_and(|mob| mob.living.effects.has(INFESTED)) {
        return;
    }
    let height = f64::from(entity.size().height);
    let launched = launches(&mut entity.random, entity.body.position, height, entity.body.rotation, difficulty);
    effects.extend(launched.into_iter().map(|(center, motion)| Effect::Infested(center, motion)));
}

pub fn launches(random: &mut LegacyRandom, [x, y, z]: [f64; 3], height: f64, [yaw, pitch]: [f32; 2], difficulty: u8) -> Vec<Launch> {
    if random.next_float() > SPAWN_CHANCE {
        return Vec::new();
    }
    let count = random.next_int_bounded(MOST - FEWEST + 1) + FEWEST;
    let kind = calcite_data::entity_type_id("minecraft:silverfish").expect("vanilla has silverfish");
    if !crate::game::spawn_eggs::can_spawn(kind, difficulty) {
        return Vec::new();
    }
    let center = [x, y + height / 2.0, z];
    let [look_x, look_y, look_z] = view_vector(pitch, yaw).map(|axis| axis as f32);
    let launch = [look_x * LAUNCH, look_y * LAUNCH * LAUNCH_LIFT, look_z * LAUNCH];
    (0..count)
        .map(|_| {
            let angle = random.next_float() * (SPREAD_HIGH - SPREAD_LOW) + SPREAD_LOW;
            (center, calcite_math::rotate_y(launch, angle).map(f64::from))
        })
        .collect()
}
