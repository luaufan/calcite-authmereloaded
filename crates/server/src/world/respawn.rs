use calcite_data::{BedRule, BlockState, Direction, RespawnRole};
use calcite_java::mth;

use super::World;
use super::beds::bed_facing;
use super::interaction::{anchor_charges, with_anchor_charges, within_bounds};
use crate::physics::{Aabb, Dimensions, Fluids, no_collision, no_collision_without};

const FORCED_HEIGHT: f64 = 0.1;
const LOOK_EPSILON: f32 = 1.0e-5;
const BORDER_MARGIN: f32 = 1.0e-5;
const QUARTER_TURN: f64 = 90.0;
const ANCHOR_RING: [[i32; 2]; 8] = [[0, -1], [-1, 0], [0, 1], [1, 0], [-1, -1], [1, -1], [-1, 1], [1, 1]];

pub struct RespawnConfig {
    pub dimension: String,
    pub position: [i32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub forced: bool,
}

pub struct Arrival {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

pub struct SpawnBlock {
    pub arrival: Arrival,
    pub depleted: Option<BlockState>,
}

trait Footing {
    fn state(&mut self, position: [i32; 3]) -> BlockState;
    fn clear(&self, area: Aabb) -> bool;
    fn world(&self) -> &World;
}

struct Loading<'a> {
    world: &'a mut World,
    level: usize,
}

impl Footing for Loading<'_> {
    fn state(&mut self, position: [i32; 3]) -> BlockState {
        self.world.block_state_loading(self.level, position)
    }

    fn clear(&self, area: Aabb) -> bool {
        no_collision(self.world, self.level, area, Fluids::Pass)
    }

    fn world(&self) -> &World {
        self.world
    }
}

struct Settled<'a> {
    world: &'a World,
    level: usize,
    gone: Option<[i32; 3]>,
}

impl Footing for Settled<'_> {
    fn state(&mut self, position: [i32; 3]) -> BlockState {
        if self.gone == Some(position) { BlockState::AIR } else { self.world.block_state(self.level, position) }
    }

    fn clear(&self, area: Aabb) -> bool {
        match self.gone {
            Some(gone) => no_collision_without(self.world, self.level, area, Fluids::Pass, gone),
            None => no_collision(self.world, self.level, area, Fluids::Pass),
        }
    }

    fn world(&self) -> &World {
        self.world
    }
}

struct Ground<F> {
    footing: F,
    level: usize,
    size: Dimensions,
}

pub fn find_spawn_block(world: &mut World, level: usize, config: &RespawnConfig, consume: bool, size: Dimensions) -> Option<SpawnBlock> {
    let dark = world.levels[level].is_dark_outside();
    let at = config.position;
    let anchor_works = world.levels[level].block_flag(calcite_data::env_ids::RESPAWN_ANCHOR_WORKS, at);
    let place = &world.levels[level];
    let sets_spawn = [BedRule::Bed, BedRule::Straw].map(|rule| place.bed_behavior(rule, at).can_set_spawn.holds(dark));
    let bed_sets_spawn = |rule| sets_spawn[usize::from(rule == BedRule::Straw)];
    let mut ground = Ground { footing: Loading { world, level }, level, size };
    let state = ground.state(at);
    match state.respawn_role() {
        RespawnRole::Anchor if (config.forced || anchor_charges(state) > 0) && anchor_works => {
            let position = ground.anchor_stand_up(at)?;
            let depleted = (!config.forced && consume).then(|| with_anchor_charges(state, anchor_charges(state) - 1));
            return Some(SpawnBlock {
                arrival: facing_block(position, at),
                depleted,
            });
        }
        RespawnRole::Bed(rule) if bed_sets_spawn(rule) => {
            let forward = bed_facing(state);
            let position = ground.bed_stand_up(at, forward, config.yaw)?;
            return Some(SpawnBlock {
                arrival: facing_block(position, at),
                depleted: None,
            });
        }
        _ => {}
    }
    let [x, y, z] = at;
    let above = ground.state([x, y + 1, z]);
    (config.forced && state.can_respawn_inside() && above.can_respawn_inside()).then(|| SpawnBlock {
        arrival: Arrival {
            position: [f64::from(x) + 0.5, f64::from(y) + FORCED_HEIGHT, f64::from(z) + 0.5],
            yaw: config.yaw,
            pitch: config.pitch,
        },
        depleted: None,
    })
}

pub fn leave_bed(world: &mut World, level: usize, at: [i32; 3], forward: Direction, yaw: f32, size: Dimensions) -> Arrival {
    stand_up(Ground { footing: Loading { world, level }, level, size }, at, forward, yaw)
}

pub fn rise_from_bed(world: &World, level: usize, (at, gone): ([i32; 3], bool), (forward, yaw): (Direction, f32), size: Dimensions) -> Arrival {
    let gone = gone.then_some(at);
    stand_up(Ground { footing: Settled { world, level, gone }, level, size }, at, forward, yaw)
}

fn stand_up<F: Footing>(mut ground: Ground<F>, at: [i32; 3], forward: Direction, yaw: f32) -> Arrival {
    let [x, y, z] = at;
    let position = ground
        .bed_stand_up(at, forward, yaw)
        .unwrap_or([f64::from(x) + 0.5, f64::from(y + 1) + FORCED_HEIGHT, f64::from(z) + 0.5]);
    facing_block(position, at)
}

pub fn is_anchor(state: BlockState) -> bool {
    matches!(state.respawn_role(), RespawnRole::Anchor)
}

fn facing_block(position: [f64; 3], block: [i32; 3]) -> Arrival {
    let [x, y, z] = block;
    let target = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
    let direction: [f64; 3] = std::array::from_fn(|axis| target[axis] - position[axis]);
    let length = direction.iter().map(|value| value * value).sum::<f64>().sqrt();
    let [dx, _, dz] = if length < f64::from(LOOK_EPSILON) { [0.0; 3] } else { direction.map(|value| value / length) };
    let yaw = mth::wrap_degrees_double(mth::rad_to_deg(mth::atan2(dz, dx)) - QUARTER_TURN) as f32;
    Arrival { position, yaw, pitch: 0.0 }
}

fn facing_angle(direction: Direction, yaw: f32) -> bool {
    let radians = f64::from(yaw * mth::DEG_TO_RAD);
    let [x, _, z] = direction.offset();
    let (dx, dz) = (-mth::sin(radians), mth::cos(radians));
    x as f32 * dx + z as f32 * dz > 0.0
}

fn bed_offsets(forward: Direction, side: Direction) -> [[i32; 2]; 10] {
    let [fx, _, fz] = forward.offset();
    let [sx, _, sz] = side.offset();
    [
        [sx, sz],
        [sx - fx, sz - fz],
        [sx - fx * 2, sz - fz * 2],
        [-fx * 2, -fz * 2],
        [-sx - fx * 2, -sz - fz * 2],
        [-sx - fx, -sz - fz],
        [-sx, -sz],
        [-sx + fx, -sz + fz],
        [fx, fz],
        [sx + fx, sz + fz],
    ]
}

fn above_bed_offsets(forward: Direction) -> [[i32; 2]; 2] {
    let [fx, _, fz] = forward.offset();
    [[0, 0], [-fx, -fz]]
}

impl<F: Footing> Ground<F> {
    fn state(&mut self, position: [i32; 3]) -> BlockState {
        self.footing.state(position)
    }

    fn anchor_stand_up(&mut self, at: [i32; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = at;
        let ring = |dy: i32| ANCHOR_RING.iter().map(move |&[dx, dz]| [x + dx, y + dy, z + dz]);
        let offsets: Vec<[i32; 3]> = ring(0).chain(ring(-1)).chain(ring(1)).chain([[x, y + 1, z]]).collect();
        [true, false]
            .into_iter()
            .find_map(|check| offsets.iter().find_map(|&position| self.safe_dismount(position, check)))
    }

    fn bed_stand_up(&mut self, at: [i32; 3], forward: Direction, yaw: f32) -> Option<[f64; 3]> {
        let right = forward.clockwise();
        let side = if facing_angle(right, yaw) { right.opposite() } else { right };
        let surround = bed_offsets(forward, side);
        let above = above_bed_offsets(forward);
        let [x, y, z] = at;
        let below = [x, y - 1, z];
        if !matches!(self.state(below).respawn_role(), RespawnRole::Bed(_)) {
            let all: Vec<[i32; 2]> = surround.iter().chain(&above).copied().collect();
            return self.at_offsets(at, &all, true).or_else(|| self.at_offsets(at, &all, false));
        }
        self.at_offsets(at, &surround, true)
            .or_else(|| self.at_offsets(below, &surround, true))
            .or_else(|| self.at_offsets(at, &above, true))
            .or_else(|| self.at_offsets(at, &surround, false))
            .or_else(|| self.at_offsets(below, &surround, false))
            .or_else(|| self.at_offsets(at, &above, false))
    }

    fn at_offsets(&mut self, [x, y, z]: [i32; 3], offsets: &[[i32; 2]], check_dangerous: bool) -> Option<[f64; 3]> {
        offsets
            .iter()
            .find_map(|&[dx, dz]| self.safe_dismount([x + dx, y, z + dz], check_dangerous))
    }

    fn safe_dismount(&mut self, position: [i32; 3], check_dangerous: bool) -> Option<[f64; 3]> {
        let [x, y, z] = position;
        let state = self.state(position);
        if check_dangerous && state.dangerous_to_players() {
            return None;
        }
        let below = self.state([x, y - 1, z]);
        let floor = floor_height(state, below);
        if floor.is_infinite() || floor >= 1.0 {
            return None;
        }
        if check_dangerous && floor <= 0.0 && below.dangerous_to_players() {
            return None;
        }
        let standing = [f64::from(x) + 0.5, f64::from(y) + floor, f64::from(z) + 0.5];
        let area = self.size.area(standing);
        if !self.footing.clear(area) {
            return None;
        }
        if state.invalid_spawn_inside() || self.state([x, y + 1, z]).invalid_spawn_inside() {
            return None;
        }
        self.inside_border(&area).then_some(standing)
    }

    fn inside_border(&self, area: &Aabb) -> bool {
        let border = &self.footing.world().levels[self.level].border;
        let margin = f64::from(BORDER_MARGIN);
        within_bounds(border, area.min[0], area.min[2]) && within_bounds(border, area.max[0] - margin, area.max[2] - margin)
    }
}

fn floor_height(state: BlockState, below: BlockState) -> f64 {
    if let Some(top) = solid_top(state) {
        return top;
    }
    match solid_top(below) {
        Some(top) if top >= 1.0 => top - 1.0,
        _ => f64::NEG_INFINITY,
    }
}

fn solid_top(state: BlockState) -> Option<f64> {
    if state.climbable_through() {
        return None;
    }
    let shape = calcite_physics::state_collision_shape(state);
    (!shape.is_empty()).then(|| shape.max(1))
}
