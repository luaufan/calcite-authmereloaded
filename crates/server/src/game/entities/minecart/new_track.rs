use calcite_data::BlockState;
use calcite_java::mth;
use calcite_worldgen::feature::LevelReader;

use super::kinds::activate;
use super::new_rails::{Stepped, adjust_to_rails, plan_step, record_step, set_rotation, settle_hill, stalled};
use super::tick::{CartAround, come_off_track, move_cart, slowdown};
use super::track::powered_rail;
use super::vector::{Vec3, horizontal, horizontal_distance, horizontal_squared, length, length_squared, normalize, scale, sub};
use super::{CartKind, gravity, state, state_mut};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::world::Level;
use crate::world::rails::{RailShape, in_rails_tag, is_rail};

const EPSILON: f32 = 1.0e-5;
const RAIL_PROBE: f64 = 0.1;
const SLIDE_SPEED: f64 = 0.0078125;
const SLIDE_SCALE: f64 = 0.02;
const WATER_SLIDE: f64 = 0.2;
const RIDER_THRESHOLD: f64 = 0.01;
const RIDER_PUSH: f64 = 0.001;
const HALT_SPEED: f64 = 0.03;
const HALT_DAMPING: f64 = 0.5;
const BOOST_THRESHOLD: f64 = 0.01;
const BOOST: f64 = 0.06;
const START_BOOST: f64 = 0.2;
const TICKS_PER_SECOND: f64 = 20.0;
const WATER_SPEED: f64 = 0.5;
const HALF_TURN: f32 = 180.0;
const QUARTER_TURN: f32 = 90.0;
const SETTLE_TILT: f32 = 0.2;
const ACTIVATOR_RAIL: &str = "minecraft:activator_rail";
const POWERED: &str = "powered";

#[derive(Default)]
struct Iteration {
    movement_left: f64,
    first: bool,
    gained_slope_speed: bool,
    halted: bool,
    boosted: bool,
}

impl Iteration {
    fn goes_on(&self) -> bool {
        self.first || self.movement_left > f64::from(EPSILON)
    }
}

pub fn snap_to_rails(entity: &mut Entity, level: &Level) {
    let pos = rail_below(level, entity.body.position);
    adjust_to_rails(entity, pos, level.block(pos), true);
}

pub fn rail_below(level: &Level, [x, y, z]: Vec3) -> [i32; 3] {
    let (xt, zt) = (mth::floor(x), mth::floor(z));
    let probe = mth::floor(y - RAIL_PROBE - f64::from(EPSILON));
    if in_rails_tag(level.block([xt, probe, zt])) { [xt, probe, zt] } else { [xt, mth::floor(y), zt] }
}

pub fn max_speed(entity: &Entity, around: &CartAround) -> f64 {
    f64::from(around.max_minecart_speed) * if entity.in_water() { WATER_SPEED } else { 1.0 } / TICKS_PER_SECOND
}

fn note_hopper_stop(entity: &mut Entity) {
    let stop = entity.body.position;
    if !entity.removed
        && let Some(cart) = state_mut(entity).filter(|cart| cart.kind == CartKind::Hopper && cart.enabled)
    {
        cart.step_stops.push(stop);
    }
}

fn cart_max_speed(entity: &Entity, around: &CartAround) -> f64 {
    super::tick::scaled_speed(entity, max_speed(entity, around))
}

pub fn tick(entity: &mut Entity, around: &CartAround, effects: &mut Vec<Effect>) {
    let mut old = entity.body.position;
    let level = &around.world.levels[around.level];
    let pos = rail_below(level, entity.body.position);
    let rail = level.block(pos);
    if entity.first_tick {
        if let Some(cart) = state_mut(entity) {
            cart.on_rails = is_rail(rail);
        }
        adjust_to_rails(entity, pos, rail, true);
    }
    let gravity = gravity(entity);
    if gravity != 0.0 {
        entity.body.delta[1] += -gravity;
    }
    move_along_track(entity, around, &mut old, effects);
}

fn move_along_track(entity: &mut Entity, around: &CartAround, old: &mut Vec3, effects: &mut Vec<Effect>) {
    let level = &around.world.levels[around.level];
    let mut iteration = Iteration { first: true, ..Iteration::default() };
    while iteration.goes_on() && !entity.removed {
        let initial = entity.body.delta;
        let pos = rail_below(level, entity.body.position);
        let rail = level.block(pos);
        let on_rails = is_rail(rail);
        if state(entity).is_some_and(|cart| cart.on_rails != on_rails) {
            if let Some(cart) = state_mut(entity) {
                cart.on_rails = on_rails;
            }
            adjust_to_rails(entity, pos, rail, false);
        }
        if on_rails {
            entity.body.reset_fall();
            *old = entity.body.position;
            if rail.block().name() == ACTIVATOR_RAIL {
                activate(entity, crate::world::interaction::is_true(rail, POWERED), around, effects);
            }
            let shape = RailShape::of(rail);
            let speed = track_speed(entity, around, horizontal(initial), &mut iteration, (pos, rail));
            iteration.movement_left = if iteration.first {
                horizontal_distance(speed)
            } else {
                iteration.movement_left + (horizontal_distance(speed) - horizontal_distance(initial))
            };
            entity.body.delta = speed;
            iteration.movement_left = step_along_track(entity, around, (pos, shape), iteration.movement_left, effects);
            note_hopper_stop(entity);
        } else {
            come_off_track(entity, around, cart_max_speed(entity, around), effects);
            iteration.movement_left = 0.0;
        }
        record_iteration(entity, around, *old, initial);
        let moved = length(sub(entity.body.position, *old)) > f64::from(EPSILON);
        if moved || iteration.first {
            entity.apply_block_effects(around.world, around.level, *old, effects);
            entity.apply_block_effects(around.world, around.level, *old, effects);
        }
        iteration.first = false;
    }
}

fn record_iteration(entity: &mut Entity, around: &CartAround, old: Vec3, initial: Vec3) {
    let step = sub(entity.body.position, old);
    let step_length = length(step);
    let on_rails = state(entity).is_some_and(|cart| cart.on_rails);
    let flipped = state(entity).is_some_and(|cart| cart.flipped);
    if step_length > f64::from(EPSILON) {
        if horizontal_squared(step) > f64::from(EPSILON) {
            let mut y_rot = HALF_TURN - super::vector::degrees_of(step[2], step[0]);
            let mut x_rot = if entity.body.on_ground && !on_rails { 0.0 } else { QUARTER_TURN - super::vector::degrees_of(horizontal_distance(step), step[1]) };
            if flipped {
                y_rot += HALF_TURN;
                x_rot *= -1.0;
            }
            set_rotation(entity, y_rot, x_rot);
        } else if !on_rails {
            let x_rot = entity.body.rotation[1];
            entity.body.rotation[1] = if entity.body.on_ground { 0.0 } else { x_rot + SETTLE_TILT * mth::wrap_degrees(0.0 - x_rot) };
        }
        record_step(entity, step_length.min(max_speed(entity, around)) as f32);
    } else if horizontal_squared(initial) > 0.0 {
        record_step(entity, 1.0);
    }
}

fn track_speed(entity: &mut Entity, around: &CartAround, mut delta: Vec3, iteration: &mut Iteration, (pos, rail): ([i32; 3], BlockState)) -> Vec3 {
    let shape = RailShape::of(rail);
    if !iteration.gained_slope_speed {
        let sloped = slope_speed(entity, delta, shape);
        if horizontal_squared(sloped) != horizontal_squared(delta) {
            iteration.gained_slope_speed = true;
            delta = sloped;
        }
    }
    if iteration.first {
        let pushed = rider_speed(around, delta);
        if horizontal_squared(pushed) != horizontal_squared(delta) {
            iteration.halted = true;
            delta = pushed;
        }
    }
    if !iteration.halted {
        let halted = halt_speed(delta, rail);
        if horizontal_squared(halted) != horizontal_squared(delta) {
            iteration.halted = true;
            delta = halted;
        }
    }
    if iteration.first {
        entity.body.delta = delta;
        delta = slowdown(entity, true);
        if length_squared(delta) > 0.0 {
            let speed = length(delta).min(cart_max_speed(entity, around));
            delta = scale(normalize(delta), speed);
        }
    }
    if !iteration.boosted {
        let boosted = boost_speed(&around.world.levels[around.level], delta, pos, rail);
        if horizontal_squared(boosted) != horizontal_squared(delta) {
            iteration.boosted = true;
            delta = boosted;
        }
    }
    delta
}

fn slope_speed(entity: &Entity, delta: Vec3, shape: RailShape) -> Vec3 {
    let mut slide = SLIDE_SPEED.max(horizontal_distance(delta) * SLIDE_SCALE);
    if entity.in_water() {
        slide *= WATER_SLIDE;
    }
    let [x, y, z] = delta;
    match shape {
        RailShape::AscendingEast => [x + -slide, y + 0.0, z + 0.0],
        RailShape::AscendingWest => [x + slide, y + 0.0, z + 0.0],
        RailShape::AscendingNorth => [x + 0.0, y + 0.0, z + slide],
        RailShape::AscendingSouth => [x + 0.0, y + 0.0, z + -slide],
        _ => delta,
    }
}

fn rider_speed(around: &CartAround, delta: Vec3) -> Vec3 {
    let Some(intent) = around.rider.filter(|intent| length_squared(*intent) > 0.0) else {
        return delta;
    };
    let riding = normalize(intent);
    if length_squared(riding) > 0.0 && horizontal_squared(delta) < RIDER_THRESHOLD {
        let push = scale(normalize([riding[0], 0.0, riding[2]]), RIDER_PUSH);
        return [delta[0] + push[0], delta[1] + push[1], delta[2] + push[2]];
    }
    delta
}

fn halt_speed(delta: Vec3, rail: BlockState) -> Vec3 {
    if powered_rail(rail) != Some(false) {
        return delta;
    }
    if length(delta) < HALT_SPEED { [0.0; 3] } else { scale(delta, HALT_DAMPING) }
}

fn boost_speed(level: &Level, delta: Vec3, pos: [i32; 3], rail: BlockState) -> Vec3 {
    if powered_rail(rail) != Some(true) {
        return delta;
    }
    if length(delta) > BOOST_THRESHOLD {
        return scale(normalize(delta), length(delta) + BOOST);
    }
    let direction = redstone_direction(level, pos, RailShape::of(rail));
    if length_squared(direction) <= 0.0 { delta } else { scale(direction, length(delta) + START_BOOST) }
}

fn redstone_direction(level: &Level, [x, y, z]: [i32; 3], shape: RailShape) -> Vec3 {
    let conductor = |at: [i32; 3]| level.redstone_conductor(level.block(at), at);
    match shape {
        RailShape::EastWest if conductor([x - 1, y, z]) => [1.0, 0.0, 0.0],
        RailShape::EastWest if conductor([x + 1, y, z]) => [-1.0, 0.0, 0.0],
        RailShape::NorthSouth if conductor([x, y, z - 1]) => [0.0, 0.0, 1.0],
        RailShape::NorthSouth if conductor([x, y, z + 1]) => [0.0, 0.0, -1.0],
        _ => [0.0; 3],
    }
}

fn step_along_track(entity: &mut Entity, around: &CartAround, (pos, shape): ([i32; 3], RailShape), movement_left: f64, effects: &mut Vec<Effect>) -> f64 {
    if movement_left < f64::from(EPSILON) {
        return 0.0;
    }
    let old = entity.body.position;
    let Some(Stepped { out, in_hill, target, movement, left }) = plan_step(entity, pos, shape, movement_left) else {
        entity.body.delta = [0.0; 3];
        return 0.0;
    };
    move_cart(entity, around, sub(target, old), effects);
    if in_hill {
        let new_rail = around.world.levels[around.level].block(target.map(mth::floor));
        let new_shape = is_rail(new_rail).then(|| RailShape::of(new_rail));
        if settle_hill(entity, shape, out, movement, new_shape) {
            return 0.0;
        }
    }
    if stalled(old, entity.body.position, target) {
        entity.body.delta = [0.0; 3];
        return 0.0;
    }
    entity.body.delta = movement;
    left
}
