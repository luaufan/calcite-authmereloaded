use super::physique::{FallRule, Physique};
use super::steps::Stride;
use super::{Body, Place, X, Z};
use crate::physics::{Dimensions, Movement};
use crate::world::recall::Recall;

#[derive(Clone)]
pub struct Stance {
    position: [f64; 3],
    delta: [f64; 3],
    fall_distance: f64,
    support: Option<[i32; 3]>,
    stride: Stride,
    fall_rule: FallRule,
    on_ground: bool,
    vertical_collision_below: bool,
    vertical_collision: bool,
    horizontal_collision: bool,
    on_ground_no_blocks: bool,
    no_gravity: bool,
    fall_reset: bool,
    needs_sync: bool,
    sync_position: bool,
    remote: bool,
}

#[derive(Clone)]
pub struct RestKey {
    stance: Stance,
    physique: Physique,
    size: Dimensions,
    edges: ([f64; 2], [f64; 2]),
}

#[derive(Clone)]
pub struct Rested {
    stance: Stance,
    movement: Option<Movement>,
}

pub type RestMemo = Option<Box<Recall<RestKey, Option<Rested>>>>;

impl Stance {
    fn of(body: &Body) -> Stance {
        Stance {
            position: body.position,
            delta: body.delta,
            fall_distance: body.fall_distance,
            support: body.support,
            stride: body.stride.clone(),
            fall_rule: body.fall_rule,
            on_ground: body.on_ground,
            vertical_collision_below: body.vertical_collision_below,
            vertical_collision: body.vertical_collision,
            horizontal_collision: body.horizontal_collision,
            on_ground_no_blocks: body.on_ground_no_blocks,
            no_gravity: body.no_gravity,
            fall_reset: body.fall_reset,
            needs_sync: body.needs_sync,
            sync_position: body.sync_position,
            remote: body.remote,
        }
    }

    fn holds(&self, body: &Body) -> bool {
        same(self.position, body.position)
            && same(self.delta, body.delta)
            && self.fall_distance.to_bits() == body.fall_distance.to_bits()
            && self.support == body.support
            && self.stride == body.stride
            && self.fall_rule == body.fall_rule
            && self.on_ground == body.on_ground
            && self.vertical_collision_below == body.vertical_collision_below
            && self.vertical_collision == body.vertical_collision
            && self.horizontal_collision == body.horizontal_collision
            && self.on_ground_no_blocks == body.on_ground_no_blocks
            && self.no_gravity == body.no_gravity
            && self.fall_reset == body.fall_reset
            && self.needs_sync == body.needs_sync
            && self.sync_position == body.sync_position
            && self.remote == body.remote
    }

    fn assume(self, body: &mut Body) {
        body.delta = self.delta;
        body.fall_distance = self.fall_distance;
        body.support = self.support;
        body.stride = self.stride;
        body.fall_rule = self.fall_rule;
        body.on_ground = self.on_ground;
        body.vertical_collision_below = self.vertical_collision_below;
        body.vertical_collision = self.vertical_collision;
        body.horizontal_collision = self.horizontal_collision;
        body.on_ground_no_blocks = self.on_ground_no_blocks;
        body.fall_reset = self.fall_reset;
        body.needs_sync = self.needs_sync;
        body.sync_position = self.sync_position;
        body.remote = self.remote;
    }
}

fn same(first: [f64; 3], second: [f64; 3]) -> bool {
    first.map(f64::to_bits) == second.map(f64::to_bits)
}

fn same_edges(first: ([f64; 2], [f64; 2]), second: ([f64; 2], [f64; 2])) -> bool {
    first.0.map(f64::to_bits) == second.0.map(f64::to_bits) && first.1.map(f64::to_bits) == second.1.map(f64::to_bits)
}

impl Body {
    fn may_rest(&self, physique: &Physique, input: [f32; 3]) -> bool {
        self.on_ground
            && input == [0.0; 3]
            && self.delta[X] == 0.0
            && self.delta[Z] == 0.0
            && self.stuck == [0.0; 3]
            && self.colliders.is_empty()
            && self.movements.is_empty()
            && self.last_climbable().is_none()
            && !physique.fall_flying()
            && !physique.immersion.in_water
            && !physique.immersion.in_lava
    }

    pub fn travel_with_input(&mut self, place: &Place, physique: &Physique, input: [f32; 3], speed: f32) {
        if !self.may_rest(physique, input) {
            return self.travel_through(place, physique, input, speed);
        }
        let level = &place.world.levels[place.level];
        let edges = level.border.edges();
        let mut memo = self.rest_memo.take();
        let known = |key: &RestKey| key.stance.holds(self) && key.physique == *physique && key.size == place.size && same_edges(key.edges, edges);
        if let Some(Some(rested)) = level.recalled(&mut memo, known) {
            rested.stance.assume(self);
            if let Some(movement) = rested.movement {
                self.record_movement(movement);
            }
            self.rest_memo = memo;
            return;
        }
        let key = RestKey { stance: Stance::of(self), physique: *physique, size: place.size, edges };
        let rested = level.learn(&mut memo, key, || {
            let motions = self.motions.len();
            self.travel_through(place, physique, input, speed);
            self.rested(motions)
        });
        self.rest_memo = memo.filter(|_| rested.is_some());
    }

    fn rested(&self, motions: usize) -> Option<Rested> {
        let movements = &self.movements;
        let alike = self.motions.len() == motions
            && movements.len() <= 1
            && self.last_climbable().is_none()
            && self.wall_impact.is_none()
            && self.stuck == [0.0; 3]
            && movements.iter().all(|movement| movement.from == movement.to);
        alike.then(|| Rested { stance: Stance::of(self), movement: movements.first().copied() })
    }
}
