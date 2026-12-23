use calcite_java::mth;
use calcite_math::java_clamp;
use calcite_physics::CollisionContext;

use super::bouncing::Collisions;
use super::physique::Physique;
use super::{Body, Place, X, Y, Z};
use crate::physics::{Aabb, Movement, Mover, horizontal_squared, length_squared, no_collision_for, remembered_collide};
use crate::world::rails::in_rails_tag;

const MOVE_EPSILON: f64 = 1.0e-7;
const EDGE_STEP: f64 = 0.05;
const IDLE_HORIZONTAL: f64 = 9.0e-6;
const IDLE_VERTICAL: f64 = 0.003;
const AIR_DRAG: f32 = 0.91;
const FLYING_VERTICAL_DRAG: f64 = 0.6;
const JUMP_THRESHOLD: f32 = 1.0e-5;
const EQUAL_EPSILON: f32 = 1.0e-5;
const SPRINT_JUMP_BOOST: f64 = 0.2;
const EFFECT_OFFSET: f32 = 0.2;
const AFFECTING_OFFSET: f32 = 0.500_001;
const FLYING_SPEED: f32 = 0.02;
const SLIPPERY: f64 = 0.6;
const FRICTION_SPEED: f32 = 0.216_000_02;
const MIN_INPUT: f64 = 1.0e-7;
const NORMALIZE_EPSILON: f32 = 1.0e-5;
const CLIMB_SPEED: f64 = 0.2;
const LEVITATION_SPEED: f64 = 0.05;
const LEVITATION_PULL: f64 = 0.2;
const STEEP_LOOK: f64 = -0.2;
const STEEP_SWIM: f64 = 0.085;
const SWIM: f64 = 0.06;
const HEAD_PROBE: f64 = 0.1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MoveCause {
    Own,
    Piston,
    Shulker,
}

pub struct Moved {
    movement: [f64; 3],
    collisions: [bool; 2],
    moved_vertically: bool,
    effect: ([i32; 3], calcite_data::BlockState),
}

impl Body {
    pub fn move_by(&mut self, place: &Place, physique: &Physique, delta: [f64; 3]) {
        self.move_as(place, physique, delta, MoveCause::Own);
    }

    pub fn move_by_shulker(&mut self, place: &Place, physique: &Physique, delta: [f64; 3]) {
        self.move_as(place, physique, delta, MoveCause::Shulker);
    }

    pub(super) fn move_as(&mut self, place: &Place, physique: &Physique, delta: [f64; 3], cause: MoveCause) {
        if let Some(moved) = self.land_as(place, physique, delta, cause) {
            self.finish_move(place, physique, moved);
        }
    }

    fn land_as(&mut self, place: &Place, physique: &Physique, delta: [f64; 3], cause: MoveCause) -> Option<Moved> {
        if physique.no_physics {
            let to = [0, 1, 2].map(|axis| self.position[axis] + delta[axis]);
            self.set_position(to);
            self.horizontal_collision = false;
            self.vertical_collision = false;
            self.vertical_collision_below = false;
            return None;
        }
        let delta = self.unstick(delta, cause == MoveCause::Piston);
        let delta = if cause == MoveCause::Own { self.back_off_from_edge(place, physique, delta) } else { delta };
        let context = self.collision_context(physique);
        let mover = Mover {
            world: place.world,
            level: place.level,
            area: self.area(place.size),
            on_ground: self.on_ground,
            max_up_step: physique.max_up_step,
            support: self.support,
            others: &self.colliders,
            context: &context,
        };
        let movement = remembered_collide(&mover, delta, &mut self.collide_memo);
        let length = length_squared(movement);
        self.follow_fall_rule(physique);
        if length > MOVE_EPSILON || length_squared(delta) - length < MOVE_EPSILON {
            let from = self.position;
            let to = [0, 1, 2].map(|axis| from[axis] + movement[axis]);
            self.record_movement(Movement { from, to, original: Some(delta) });
            self.set_position(to);
        }
        let x_collision = !equal(delta[X], movement[X]);
        let z_collision = !equal(delta[Z], movement[Z]);
        self.horizontal_collision = x_collision || z_collision;
        let moved_vertically = delta[Y].abs() > 0.0;
        if moved_vertically || physique.authoritative {
            self.vertical_collision = delta[Y] != movement[Y];
            self.vertical_collision_below = self.vertical_collision && delta[Y] < 0.0;
            let below = self.vertical_collision_below;
            let horizontal = self.horizontal_collision;
            self.set_on_ground_with_movement(place, &self.collision_context(physique), below, horizontal, movement);
        }
        let effect_pos = self.on_pos_below(place, EFFECT_OFFSET);
        let effect_state = place.block(effect_pos);
        Some(Moved { movement, collisions: [x_collision, z_collision], moved_vertically, effect: (effect_pos, effect_state) })
    }

    fn finish_move(&mut self, place: &Place, physique: &Physique, moved: Moved) {
        let Moved { movement, collisions: [x_collision, z_collision], moved_vertically, effect } = moved;
        if physique.simulates && (moved_vertically && self.vertical_collision || self.horizontal_collision) {
            let collisions = Collisions { x: x_collision, z: z_collision, movement, effect_state: effect.1 };
            self.restitute(place, physique, &collisions);
        }
        self.emit_steps(place, physique, movement, effect);
        let factor = f64::from(self.block_speed_factor(place, physique));
        self.delta = [self.delta[X] * factor, self.delta[Y] * 1.0, self.delta[Z] * factor];
    }

    fn unstick(&mut self, delta: [f64; 3], piston: bool) -> [f64; 3] {
        if length_squared(self.stuck) <= MOVE_EPSILON {
            return delta;
        }
        let stuck = std::mem::take(&mut self.stuck);
        self.delta = [0.0; 3];
        if piston { delta } else { [0, 1, 2].map(|axis| delta[axis] * stuck[axis]) }
    }

    fn back_off_from_edge(&self, place: &Place, physique: &Physique, delta: [f64; 3]) -> [f64; 3] {
        let max_down = physique.max_up_step;
        let context = self.collision_context(physique);
        if physique.flying
            || delta[Y] > 0.0
            || !physique.shift_key_down
            || !self.is_above_ground(place, &context, max_down)
        {
            return delta;
        }
        let max_down = f64::from(max_down);
        let (mut dx, mut dz) = (delta[X], delta[Z]);
        let step_x = signum(dx) * EDGE_STEP;
        let step_z = signum(dz) * EDGE_STEP;
        while dx != 0.0 && self.can_fall_at_least(place, &context, dx, 0.0, max_down) {
            if dx.abs() <= EDGE_STEP {
                dx = 0.0;
                break;
            }
            dx -= step_x;
        }
        while dz != 0.0 && self.can_fall_at_least(place, &context, 0.0, dz, max_down) {
            if dz.abs() <= EDGE_STEP {
                dz = 0.0;
                break;
            }
            dz -= step_z;
        }
        while dx != 0.0 && dz != 0.0 && self.can_fall_at_least(place, &context, dx, dz, max_down) {
            dx = if dx.abs() <= EDGE_STEP { 0.0 } else { dx - step_x };
            dz = if dz.abs() <= EDGE_STEP { 0.0 } else { dz - step_z };
        }
        [dx, delta[Y], dz]
    }

    fn is_above_ground(&self, place: &Place, context: &CollisionContext, max_down: f32) -> bool {
        let max_down = f64::from(max_down);
        self.on_ground
            || self.fall_distance < max_down
                && !self.can_fall_at_least(place, context, 0.0, 0.0, max_down - self.fall_distance)
    }

    fn can_fall_at_least(&self, place: &Place, context: &CollisionContext, dx: f64, dz: f64, min_height: f64) -> bool {
        let area = self.area(place.size);
        let probe = Aabb::new(
            [
                area.min[X] + MOVE_EPSILON + dx,
                area.min[Y] - min_height - MOVE_EPSILON,
                area.min[Z] + MOVE_EPSILON + dz,
            ],
            [
                area.max[X] - MOVE_EPSILON + dx,
                area.min[Y],
                area.max[Z] - MOVE_EPSILON + dz,
            ],
        );
        no_collision_for(place.world, place.level, probe, context)
    }

    fn block_speed_factor(&self, place: &Place, physique: &Physique) -> f32 {
        let here = place.block(self.block_position());
        if physique.rail_bound && in_rails_tag(here) {
            return 1.0;
        }
        let speed_here = here.speed_factor();
        let factor = if here.keeps_own_speed_factor() || speed_here != 1.0 {
            speed_here
        } else {
            place.block(self.on_pos_below(place, physique.movement_offset)).speed_factor()
        };
        factor + physique.movement_efficiency * (1.0 - factor)
    }

    fn block_jump_factor(&self, place: &Place) -> f32 {
        let here = place.block(self.block_position()).jump_factor();
        if here == 1.0 {
            place.block(self.on_pos_below(place, AFFECTING_OFFSET)).jump_factor()
        } else {
            here
        }
    }

    pub fn jump_from_ground(&mut self, place: &Place, physique: &Physique) {
        self.jump_from_ground_scaled(place, physique, 1.0);
    }

    pub fn jump_power(&self, place: &Place, physique: &Physique, multiplier: f32) -> f32 {
        physique.jump_strength * multiplier * self.block_jump_factor(place) + physique.afflicted.jump_boost
    }

    pub fn jump_from_ground_scaled(&mut self, place: &Place, physique: &Physique, multiplier: f32) {
        let power = self.jump_power(place, physique, multiplier);
        if power <= JUMP_THRESHOLD {
            return;
        }
        self.delta[Y] = f64::from(power).max(self.delta[Y]);
        if physique.sprinting {
            let angle = f64::from(self.rotation[0] * mth::DEG_TO_RAD);
            self.delta[X] += -f64::from(mth::sin(angle)) * SPRINT_JUMP_BOOST;
            self.delta[Y] += 0.0;
            self.delta[Z] += f64::from(mth::cos(angle)) * SPRINT_JUMP_BOOST;
        }
        self.needs_sync = true;
    }

    pub fn travel(&mut self, place: &Place, physique: &Physique) {
        if physique.flying {
            self.reset_fall();
        }
        let mut delta = self.delta;
        if horizontal_squared(delta) < IDLE_HORIZONTAL {
            delta[X] = 0.0;
            delta[Z] = 0.0;
        }
        if delta[Y].abs() < IDLE_VERTICAL {
            delta[Y] = 0.0;
        }
        self.delta = delta;
        self.reset_fall_while_floating(physique);
        if physique.swimming {
            self.swim_along_look(place, physique);
        }
        let original_y = self.delta[Y];
        self.travel_with_input(place, physique, [0.0; 3], physique.speed);
        if physique.flying {
            self.delta[Y] = original_y * FLYING_VERTICAL_DRAG;
        }
    }

    pub fn reset_fall_while_floating(&mut self, physique: &Physique) {
        if physique.afflicted.slow_falling || physique.afflicted.levitation.is_some() {
            self.reset_fall();
        }
    }

    fn swim_along_look(&mut self, place: &Place, physique: &Physique) {
        let look = view_vector(self.rotation[1], self.rotation[0])[Y];
        let multiplier = if look < STEEP_LOOK { STEEP_SWIM } else { SWIM };
        let [x, y, z] = self.position;
        let head = [x.floor() as i32, (y + 1.0 - HEAD_PROBE).floor() as i32, z.floor() as i32];
        if look <= 0.0 || physique.jumping || !place.world.levels[place.level].fluid(head).is_empty() {
            self.delta[Y] += (look - self.delta[Y]) * multiplier;
        }
    }

    pub(super) fn travel_through(&mut self, place: &Place, physique: &Physique, input: [f32; 3], speed: f32) {
        if self.travels_in_fluid(place, physique) {
            self.travel_in_fluid(place, physique, input, speed);
        } else if physique.fall_flying && !self.on_climbable(place, physique) {
            self.travel_fall_flying(place, physique);
        } else {
            self.travel_in_air(place, physique, input, speed);
        }
    }

    pub fn glide_ends_climbing(&self, place: &Place, physique: &Physique) -> bool {
        !self.travels_in_fluid(place, physique) && physique.fall_flying && self.on_climbable(place, physique)
    }

    fn travels_in_fluid(&self, place: &Place, physique: &Physique) -> bool {
        let immersed = physique.immersion.in_water || physique.immersion.in_lava;
        immersed && !(physique.stands_on_lava && self.feet_in_lava(place))
    }

    fn feet_in_lava(&self, place: &Place) -> bool {
        let block = self.position.map(|axis| axis.floor() as i32);
        place.world.levels[place.level].fluid(block).kind().is_lava()
    }

    fn travel_in_air(&mut self, place: &Place, physique: &Physique, input: [f32; 3], speed: f32) {
        let below = self.on_pos_below(place, AFFECTING_OFFSET);
        let block_friction = if self.on_ground {
            modified_friction(place.block(below).friction(), physique.friction_modifier)
        } else {
            1.0
        };
        let relative_speed = if !self.on_ground {
            FLYING_SPEED
        } else if f64::from(block_friction) > SLIPPERY {
            speed * (FRICTION_SPEED / (block_friction * block_friction * block_friction))
        } else {
            speed
        };
        self.move_relative(relative_speed, input);
        self.delta = self.handle_on_climbable(place, physique, self.delta);
        self.move_by(place, physique, self.delta);
        let mut movement = self.delta;
        if (self.horizontal_collision || physique.jumping) && self.climbs_in_air(place, physique) {
            movement[Y] = CLIMB_SPEED;
        }
        let movement_y = match physique.afflicted.levitation {
            Some(amplifier) => movement[Y] + (LEVITATION_SPEED * f64::from(amplifier + 1) - movement[Y]) * LEVITATION_PULL,
            None => movement[Y] - self.effective_gravity(physique),
        };
        if physique.discard_friction {
            self.delta = [movement[X], movement_y, movement[Z]];
            return;
        }
        let air_drag = modified_friction(AIR_DRAG, physique.air_drag_modifier);
        let friction = f64::from(block_friction * air_drag);
        let vertical = f64::from(physique.air_drag());
        self.delta = [movement[X] * friction, movement_y * vertical, movement[Z] * friction];
    }
}

pub fn view_vector(x_rot: f32, y_rot: f32) -> [f64; 3] {
    let (real_x, real_y) = (x_rot * mth::DEG_TO_RAD, -y_rot * mth::DEG_TO_RAD);
    let (y_cos, y_sin) = (mth::cos(f64::from(real_y)), mth::sin(f64::from(real_y)));
    let (x_cos, x_sin) = (mth::cos(f64::from(real_x)), mth::sin(f64::from(real_x)));
    [f64::from(y_sin * x_cos), f64::from(-x_sin), f64::from(y_cos * x_cos)]
}

pub(in crate::game) fn input_vector(input: [f32; 3], speed: f32, y_rot: f32) -> [f64; 3] {
    let input = input.map(f64::from);
    let length = input[X] * input[X] + input[Y] * input[Y] + input[Z] * input[Z];
    if length < MIN_INPUT {
        return [0.0; 3];
    }
    let direction = if length > 1.0 {
        let distance = length.sqrt();
        if distance < f64::from(NORMALIZE_EPSILON) { [0.0; 3] } else { input.map(|value| value / distance) }
    } else {
        input
    };
    let movement = direction.map(|value| value * f64::from(speed));
    let angle = f64::from(y_rot * mth::DEG_TO_RAD);
    let (sin, cos) = (f64::from(mth::sin(angle)), f64::from(mth::cos(angle)));
    [movement[X] * cos - movement[Z] * sin, movement[Y], movement[Z] * cos + movement[X] * sin]
}

impl Physique {
    pub fn air_drag(&self) -> f32 {
        modified_friction(self.air_drag, self.air_drag_modifier)
    }
}

fn modified_friction(friction: f32, modifier: f32) -> f32 {
    java_clamp(1.0 - (1.0 - friction) * modifier, 0.0, 1.0)
}

fn equal(first: f64, second: f64) -> bool {
    (second - first).abs() < f64::from(EQUAL_EPSILON)
}

fn signum(value: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        value
    } else {
        1.0f64.copysign(value)
    }
}

