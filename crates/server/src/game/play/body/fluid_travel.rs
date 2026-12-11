use super::moving::input_vector;
use super::physique::Physique;
use super::{Body, Place, Y};
use crate::physics::{contains_any_liquid, no_collision_at};

const FLUID_SPEED: f32 = 0.02;
const SPRINT_WATER_SLOW_DOWN: f32 = 0.9;
const WATER_WALKER_SLOW_DOWN: f32 = 0.546_000_06;
const WATER_WALKER_AIRBORNE: f32 = 0.5;
const DOLPHINS_GRACE_SLOW_DOWN: f32 = 0.96;
const FLUID_VERTICAL_DRAG: f32 = 0.8;
const CLIMB_SPEED: f64 = 0.2;
const LAVA_DRAG: f64 = 0.5;
const LAVA_GRAVITY_SHARE: f64 = 4.0;
const FLUID_GRAVITY_SHARE: f64 = 16.0;
const FALL_SETTLE: f64 = 0.005;
const FALL_SETTLE_RANGE: f64 = 0.003;
const FALL_SETTLED: f64 = -0.003;
const JUMP_OUT_CLEARANCE: f32 = 0.6;
const JUMP_OUT_SPEED: f32 = 0.3;
const SLOW_FALL_GRAVITY: f64 = 0.01;

impl Body {
    pub(super) fn effective_gravity(&self, physique: &Physique) -> f64 {
        let gravity = self.gravity(physique);
        if self.delta[Y] <= 0.0 && physique.afflicted.slow_falling { gravity.min(SLOW_FALL_GRAVITY) } else { gravity }
    }

    pub fn move_relative(&mut self, speed: f32, input: [f32; 3]) {
        let push = input_vector(input, speed, self.rotation[0]);
        self.delta = [0, 1, 2].map(|axis| self.delta[axis] + push[axis]);
    }

    pub(super) fn travel_in_fluid(&mut self, place: &Place, physique: &Physique, input: [f32; 3], speed: f32) {
        let falling = self.delta[Y] <= 0.0;
        let old_y = self.position[Y];
        let gravity = self.effective_gravity(physique);
        if physique.immersion.in_water {
            self.travel_in_water(place, physique, (input, speed), gravity, falling);
        } else {
            self.travel_in_lava(place, physique, input, gravity, falling);
        }
        self.jump_out_of_fluid(place, physique, old_y);
    }

    fn travel_in_water(&mut self, place: &Place, physique: &Physique, (input, speed): ([f32; 3], f32), gravity: f64, falling: bool) {
        let mut slow_down = if physique.sprinting { SPRINT_WATER_SLOW_DOWN } else { physique.water_slow_down };
        let mut push_speed = FLUID_SPEED;
        let mut walker = physique.water_efficiency;
        if !self.on_ground {
            walker *= WATER_WALKER_AIRBORNE;
        }
        if walker > 0.0 {
            slow_down += (WATER_WALKER_SLOW_DOWN - slow_down) * walker;
            push_speed += (speed - push_speed) * walker;
        }
        if physique.afflicted.dolphins_grace {
            slow_down = DOLPHINS_GRACE_SLOW_DOWN;
        }
        self.move_relative(push_speed, input);
        self.move_by(place, physique, self.delta);
        let mut movement = self.delta;
        if self.horizontal_collision && self.on_climbable(place, physique) {
            movement[Y] = CLIMB_SPEED;
        }
        let slow_down = f64::from(slow_down);
        let movement = [movement[0] * slow_down, movement[Y] * f64::from(FLUID_VERTICAL_DRAG), movement[2] * slow_down];
        self.delta = fluid_falling(movement, gravity, falling, physique.sprinting);
    }

    fn travel_in_lava(&mut self, place: &Place, physique: &Physique, input: [f32; 3], gravity: f64, falling: bool) {
        self.move_relative(FLUID_SPEED, input);
        self.move_by(place, physique, self.delta);
        let [x, y, z] = self.delta;
        self.delta = if physique.immersion.shallow_lava {
            let damped = [x * LAVA_DRAG, y * f64::from(FLUID_VERTICAL_DRAG), z * LAVA_DRAG];
            fluid_falling(damped, gravity, falling, physique.sprinting)
        } else {
            [x * LAVA_DRAG, y * LAVA_DRAG, z * LAVA_DRAG]
        };
        if gravity != 0.0 {
            self.delta[Y] += -gravity / LAVA_GRAVITY_SHARE;
        }
    }

    fn jump_out_of_fluid(&mut self, place: &Place, physique: &Physique, old_y: f64) {
        if !(physique.jumping || physique.swimming || physique.controlled) {
            return;
        }
        let [x, y, z] = self.delta;
        let rise = y + f64::from(JUMP_OUT_CLEARANCE) - self.position[Y] + old_y;
        if self.horizontal_collision && self.is_free(place, physique, [x, rise, z]) {
            self.delta[Y] = f64::from(JUMP_OUT_SPEED);
        }
    }

    fn is_free(&self, place: &Place, physique: &Physique, offset: [f64; 3]) -> bool {
        let area = self.area(place.size).moved(offset);
        no_collision_at(place.world, place.level, (area, self.position), &self.collision_context(physique), &self.colliders) && !contains_any_liquid(place.world, place.level, &area)
    }
}

fn fluid_falling([x, y, z]: [f64; 3], gravity: f64, falling: bool, sprinting: bool) -> [f64; 3] {
    if gravity == 0.0 || sprinting {
        return [x, y, z];
    }
    let share = gravity / FLUID_GRAVITY_SHARE;
    let settled = falling && (y - FALL_SETTLE).abs() >= FALL_SETTLE_RANGE && (y - share).abs() < FALL_SETTLE_RANGE;
    [x, if settled { FALL_SETTLED } else { y - share }, z]
}
