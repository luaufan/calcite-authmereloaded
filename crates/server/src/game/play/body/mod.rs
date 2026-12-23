mod bouncing;
mod climbing;
mod collider;
mod fluid_travel;
mod gliding;
mod moving;
mod passage;
mod physique;
mod piston;
mod resting;
mod steps;
mod wading;

use calcite_math::JavaFloat;
use std::array;
use std::cell::Cell;

use calcite_data::BlockState;
use calcite_math::java_clamp;
use calcite_physics::{CollisionContext, SUPPORT_OFFSET};
use calcite_world::SavedPlayer;

use super::relative::Relatives;
use crate::world::fluids::FluidMemo;
use crate::physics::{Aabb, CollideMemo, Dimensions, InsideMemo, Movement, SupportMemo, WallMemo, find_supporting_block, remembered_supporting_block};
use crate::world::World;

pub use moving::view_vector;
pub(in crate::game) use moving::input_vector;
pub use collider::Collider;
pub use physique::{Afflicted, Bearing, Grip, Immersion, Physique, StepSound};
pub use bouncing::bounce_sound;
pub use steps::{Footstep, WingBeat};
pub use wading::{Pushing, Wading};
use physique::FallRule;
use steps::Stride;

const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;
const MAX_LOADED_MOTION: f64 = 10.0;
const SUPPORT_PROBE: f64 = 1.0e-6;
const MAX_HORIZONTAL: f64 = 3.0e7;
const LANDING_OFFSET: f32 = 0.2;
pub const NEW_ENTITY_TURN: f32 = 360.0;

pub struct Place<'a> {
    pub world: &'a World,
    pub level: usize,
    pub size: Dimensions,
}

impl Place<'_> {
    fn block(&self, position: [i32; 3]) -> BlockState {
        self.world.block_state(self.level, position)
    }
}

#[derive(Clone)]
pub enum Motion {
    Moved([f64; 3]),
    Stepped(Footstep),
    SteppedOn { state: BlockState, above: BlockState, position: [f64; 3] },
    Swam { volume: f32, position: [f64; 3] },
    Chimed([f64; 3]),
    Bounced([i32; 3]),
    Vibrated { event: calcite_data::GameEvent, position: [f64; 3], affected: Option<BlockState> },
}

#[derive(Clone)]
pub struct Landing {
    pub distance: f64,
    pub pos: [i32; 3],
    pub climbed: Option<[i32; 3]>,
}

#[derive(Clone)]
#[repr(C)]
pub struct Body {
    pub position: [f64; 3],
    pub delta: [f64; 3],
    pub stuck: [f64; 3],
    pub rotation: [f32; 2],
    pub head: f32,
    pub on_ground: bool,
    pub vertical_collision_below: bool,
    fall_reset: bool,
    placed: bool,
    pub needs_sync: bool,
    pub sync_position: bool,
    horizontal_collision: bool,
    vertical_collision: bool,
    no_gravity: bool,
    on_ground_no_blocks: bool,
    pub fall_distance: f64,
    pub colliders: Vec<Aabb>,
    support: Option<[i32; 3]>,
    fall_rule: FallRule,
    remote: bool,
    motions: Vec<Motion>,
    movements: Vec<Movement>,
    final_movements: Vec<Movement>,
    stride: Stride,
    wall_impact: Option<f32>,
    piston: piston::PistonDeltas,
    last_climbable: Cell<Option<[i32; 3]>>,
    support_memo: SupportMemo,
    collide_memo: CollideMemo,
    pub(crate) wall_memo: WallMemo,
    pub(super) fluid_memo: FluidMemo,
    pub(in crate::game) inside_memo: InsideMemo,
    rest_memo: resting::RestMemo,
}

impl Body {
    pub fn reset_fall(&mut self) {
        self.fall_distance = 0.0;
        self.fall_reset = true;
    }

    pub fn take_fall_reset(&mut self) -> bool {
        std::mem::take(&mut self.fall_reset)
    }

    pub fn load(position: [f64; 3], rotation: [f32; 2], saved: Option<&SavedPlayer>) -> Body {
        let motion = saved
            .and_then(|saved| saved.motion)
            .unwrap_or_default()
            .map(|value| if value.abs() > MAX_LOADED_MOTION { 0.0 } else { value });
        Body {
            position,
            rotation,
            head: rotation[0],
            motions: Vec::new(),
            movements: Vec::new(),
            final_movements: Vec::new(),
            stuck: [0.0; 3],
            stride: Stride::default(),
            delta: motion,
            on_ground: saved.and_then(|saved| saved.on_ground).unwrap_or(false),
            vertical_collision_below: false,
            fall_distance: saved.and_then(|saved| saved.fall_distance).unwrap_or(0.0),
            fall_reset: false,
            placed: false,
            needs_sync: false,
            sync_position: false,
            horizontal_collision: false,
            vertical_collision: false,
            no_gravity: saved.and_then(|saved| saved.no_gravity).unwrap_or(false),
            support: None,
            on_ground_no_blocks: false,
            wall_impact: None,
            colliders: Vec::new(),
            piston: piston::PistonDeltas::default(),
            last_climbable: Cell::new(None),
            support_memo: None,
            collide_memo: None,
            wall_memo: None,
            fluid_memo: None,
            inside_memo: None,
            rest_memo: None,
            fall_rule: FallRule::Landing,
            remote: false,
        }
    }

    pub fn spawned(position: [f64; 3], rotation: [f32; 2], delta: [f64; 3]) -> Body {
        Body {
            position,
            rotation,
            head: rotation[0],
            motions: Vec::new(),
            movements: Vec::new(),
            final_movements: Vec::new(),
            stuck: [0.0; 3],
            stride: Stride::default(),
            delta,
            on_ground: false,
            vertical_collision_below: false,
            fall_distance: 0.0,
            fall_reset: false,
            placed: false,
            needs_sync: false,
            sync_position: false,
            horizontal_collision: false,
            vertical_collision: false,
            no_gravity: false,
            support: None,
            on_ground_no_blocks: false,
            wall_impact: None,
            colliders: Vec::new(),
            piston: piston::PistonDeltas::default(),
            last_climbable: Cell::new(None),
            support_memo: None,
            collide_memo: None,
            wall_memo: None,
            fluid_memo: None,
            inside_memo: None,
            rest_memo: None,
            fall_rule: FallRule::Landing,
            remote: false,
        }
    }

    pub fn push(&mut self, impulse: [f64; 3]) {
        if impulse.iter().all(|axis| axis.is_finite()) {
            self.delta = [0, 1, 2].map(|axis| self.delta[axis] + impulse[axis]);
            self.needs_sync = true;
        }
    }

    pub fn collisions(&self) -> [bool; 2] {
        [self.vertical_collision, self.horizontal_collision]
    }

    pub fn area(&self, size: Dimensions) -> Aabb {
        size.area(self.position)
    }

    pub fn gravity(&self, physique: &Physique) -> f64 {
        if self.no_gravity { 0.0 } else { physique.gravity }
    }

    pub fn support(&self) -> Option<[i32; 3]> {
        self.support
    }

    pub fn on_pos(&self) -> [i32; 3] {
        calcite_physics::on_pos_below(self.position, self.support, SUPPORT_OFFSET, |_| BlockState::AIR)
    }

    pub fn no_gravity(&self) -> bool {
        self.no_gravity
    }

    pub fn snap_to(&mut self, [x, y, z]: [f64; 3], rotation: [f32; 2]) {
        self.set_position([
            x.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL),
            y,
            z.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL),
        ]);
        self.snap_rotation(rotation);
    }

    pub fn set_position(&mut self, position: [f64; 3]) {
        if position != self.position {
            self.position = position;
            self.placed = false;
            self.motions.push(Motion::Moved(position));
        }
    }

    pub fn put_quietly(&mut self, position: [f64; 3]) -> [f64; 3] {
        self.placed = false;
        std::mem::replace(&mut self.position, position)
    }

    pub fn take_unplaced(&mut self) -> bool {
        !std::mem::replace(&mut self.placed, true)
    }

    pub fn has_motions(&self) -> bool {
        !self.motions.is_empty()
    }

    #[inline]
    pub fn take_motions_vec(&mut self) -> Vec<Motion> {
        if self.motions.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut self.motions)
        }
    }

    pub fn face(&mut self, [y_rot, x_rot]: [f32; 2]) {
        self.set_y_rot(y_rot);
        self.set_x_rot(x_rot);
    }

    pub fn snap_rotation(&mut self, [y_rot, x_rot]: [f32; 2]) {
        self.set_y_rot(y_rot % 360.0);
        self.set_x_rot(java_clamp(x_rot, -90.0, 90.0) % 360.0);
    }

    pub fn teleport_to(&mut self, change: [f64; 3], rotation: [f32; 2], relatives: Relatives) {
        self.teleport_from(self.delta, change, rotation, relatives);
    }

    pub fn teleport_from(&mut self, known_movement: [f64; 3], change: [f64; 3], [y_rot, x_rot]: [f32; 2], relatives: Relatives) {
        let start = self.position;
        self.set_position(array::from_fn(|axis| {
            let offset = if relatives.has_position(axis) { start[axis] } else { 0.0 };
            offset + change[axis]
        }));
        let [start_y_rot, start_x_rot] = self.rotation;
        let y_offset = if relatives.has_y_rot() { start_y_rot } else { 0.0 };
        let x_offset = if relatives.has_x_rot() { start_x_rot } else { 0.0 };
        self.set_y_rot(y_offset + y_rot);
        self.head = y_offset + y_rot;
        self.set_x_rot(java_clamp(x_offset + x_rot, -90.0, 90.0));
        let mut delta = known_movement;
        if relatives.rotates_delta() {
            delta = turned_delta(delta, start_x_rot - self.rotation[1], start_y_rot - self.rotation[0]);
        }
        self.delta = array::from_fn(|axis| if relatives.has_delta(axis) { delta[axis] + 0.0 } else { 0.0 });
        self.movements.clear();
    }

    pub fn force_rotation(&mut self, [y_rot, x_rot]: [f32; 2], relatives: Relatives) {
        let [current_y_rot, current_x_rot] = self.rotation;
        let absolute_y_rot = if relatives.has_y_rot() { current_y_rot + y_rot } else { y_rot };
        self.set_y_rot(absolute_y_rot);
        self.head = absolute_y_rot;
        self.set_x_rot(if relatives.has_x_rot() { current_x_rot + x_rot } else { x_rot });
    }

    fn set_y_rot(&mut self, y_rot: f32) {
        if y_rot.is_finite() {
            self.rotation[0] = y_rot;
        }
    }

    fn set_x_rot(&mut self, x_rot: f32) {
        if x_rot.is_finite() {
            self.rotation[1] = (x_rot % 360.0).java_clamp(-90.0, 90.0);
        }
    }

    pub fn set_on_ground(&mut self, place: &Place, context: &CollisionContext, on_ground: bool) {
        self.on_ground = on_ground;
        self.check_supporting_block(place, context, on_ground, None);
    }

    pub fn set_on_ground_with_movement(
        &mut self,
        place: &Place,
        context: &CollisionContext,
        on_ground: bool,
        horizontal_collision: bool,
        movement: [f64; 3],
    ) {
        self.on_ground = on_ground;
        self.horizontal_collision = horizontal_collision;
        self.check_supporting_block(place, context, on_ground, Some(movement));
    }

    pub fn check_supporting_block(
        &mut self,
        place: &Place,
        context: &CollisionContext,
        on_ground: bool,
        movement: Option<[f64; 3]>,
    ) {
        if !on_ground {
            self.on_ground_no_blocks = false;
            self.support = None;
            return;
        }
        let area = self.area(place.size);
        let probe = Aabb::new(
            [area.min[X], area.min[Y] - SUPPORT_PROBE, area.min[Z]],
            [area.max[X], area.min[Y], area.max[Z]],
        );
        let mut support = remembered_supporting_block(place.world, place.level, context, probe, self.position, &mut self.support_memo);
        if support.is_some() || self.on_ground_no_blocks {
            self.support = support;
        } else if let Some(movement) = movement {
            let behind = probe.moved([-movement[X], 0.0, -movement[Z]]);
            support = find_supporting_block(place.world, place.level, context, behind, self.position);
            self.support = support;
        }
        self.on_ground_no_blocks = support.is_none();
    }

    pub fn touching_unloaded_chunk(&self, place: &Place) -> bool {
        let area = self.area(place.size).inflate([1.0; 3]);
        let low = [area.min[X].floor() as i32, area.min[Z].floor() as i32];
        let high = [area.max[X].ceil() as i32, area.max[Z].ceil() as i32];
        !place.world.levels[place.level].has_columns_at(low, high)
    }

    pub fn check_fall(&mut self, place: &Place, context: &CollisionContext, movement: [f64; 3], on_ground: bool, multiplier: f32) -> Option<Landing> {
        self.check_supporting_block(place, context, on_ground, Some(movement));
        self.add_fall(movement[Y], multiplier);
        if !on_ground {
            return None;
        }
        Some(Landing {
            distance: self.fall_distance,
            pos: self.on_pos_below(place, LANDING_OFFSET),
            climbed: self.last_climbable.take(),
        })
    }

    pub fn add_fall(&mut self, movement_y: f64, multiplier: f32) {
        if movement_y < 0.0 {
            self.fall_distance -= movement_y;
        }
        self.fall_distance *= f64::from(multiplier);
    }

    pub fn authoritative(&self) -> bool {
        !self.remote
    }

    pub fn accumulate_fall(&mut self, movement_y: f64, multiplier: f32, pos: [i32; 3]) -> Option<Landing> {
        self.add_fall(movement_y, multiplier);
        match self.fall_rule {
            FallRule::Landing => {
                if !self.on_ground {
                    return None;
                }
                let climbed = self.last_climbable.take();
                let landing = (self.fall_distance > 0.0).then_some(Landing { distance: self.fall_distance, pos, climbed });
                self.reset_fall();
                landing
            }
            FallRule::Ignored => None,
            FallRule::Reset => {
                self.reset_fall();
                None
            }
            FallRule::Boat { passenger } => {
                if !passenger && self.on_ground {
                    self.reset_fall();
                }
                None
            }
        }
    }

    pub fn follow_fall_rule(&mut self, physique: &Physique) {
        self.fall_rule = physique.fall;
        self.remote = !physique.authoritative;
    }

    pub fn block_center_within(&self, point: [f64; 3], range: f64) -> bool {
        let center = self.block_position().map(|axis| f64::from(axis) + 0.5);
        let distance: f64 = (0..3).map(|axis| (center[axis] - point[axis]) * (center[axis] - point[axis])).sum();
        distance < range * range
    }

    pub fn vertical_collision(&self) -> bool {
        self.vertical_collision
    }

    pub fn horizontal_collision(&self) -> bool {
        self.horizontal_collision
    }

    pub fn block_position(&self) -> [i32; 3] {
        self.position.map(|value| value.floor() as i32)
    }

    pub fn landing_pos(&self, place: &Place) -> [i32; 3] {
        self.on_pos_below(place, LANDING_OFFSET)
    }

    pub fn on_pos_below(&self, place: &Place, offset: f32) -> [i32; 3] {
        calcite_physics::on_pos_below(self.position, self.support, offset, |support| place.block(support))
    }
}

fn turned_delta([x, y, z]: [f64; 3], x_turn: f32, y_turn: f32) -> [f64; 3] {
    let (cos, sin) = cos_sin(x_turn);
    let (y, z) = (y * cos + z * sin, z * cos - y * sin);
    let (cos, sin) = cos_sin(y_turn);
    [x * cos + z * sin, y, z * cos - x * sin]
}

fn cos_sin(degrees: f32) -> (f64, f64) {
    let radians = f64::from(f64::from(degrees).to_radians() as f32);
    (f64::from(calcite_java::mth::cos(radians)), f64::from(calcite_java::mth::sin(radians)))
}
