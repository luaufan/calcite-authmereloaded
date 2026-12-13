use calcite_math::JavaFloat;
use calcite_data::BlockState;

use crate::game::entities::Entities;
use crate::game::entity_collisions::no_hard_collision;
use crate::physics::{Aabb, Dimensions, Fluids, no_collision, no_entity_collision};
use crate::world::interaction::{has_tag, hits_border};
use crate::world::{Level, World};

pub const ATTEMPTS: usize = 16;
pub const NOT_TELEPORTED_TO: &str = "minecraft:consumable_does_not_teleport_to";
pub const TELEPORT_EVENT: u8 = 46;
pub const DIRECTIONAL_PARTICLES: i32 = 2017;
const CAN_TELEPORT_TO: &str = "minecraft:entities_can_teleport_to";
const PACKED_RADIUS: i32 = 127;
const BORDER_INSET: f64 = 1.0E-5_f32 as f64;

pub struct Destination<'a> {
    pub world: &'a World,
    pub level: usize,
    pub size: Dimensions,
    pub hard: Hard<'a>,
}

pub enum Hard<'a> {
    Store(&'a Entities),
    Boxes(&'a [Aabb]),
    Unchecked,
}

impl<'a> Hard<'a> {
    pub fn of(store: Option<&'a Entities>) -> Hard<'a> {
        store.map_or(Hard::Unchecked, Hard::Store)
    }

    fn free(&self, area: &Aabb) -> bool {
        match self {
            Hard::Store(store) => no_hard_collision(store, area, None),
            Hard::Boxes(boxes) => no_entity_collision(area, boxes),
            Hard::Unchecked => true,
        }
    }
}

pub fn block_pos([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x.floor() as i32, y.floor() as i32, z.floor() as i32]
}

pub fn pack_difference(origin: [i32; 3], target: [i32; 3]) -> i32 {
    let [x, y, z]: [i32; 3] = std::array::from_fn(|axis| (target[axis] - origin[axis]).clamp(-PACKED_RADIUS, PACKED_RADIUS));
    let radius = PACKED_RADIUS;
    ((x + radius) << 16) | ((y + radius) << 8) | (z + radius)
}

pub fn random_target(level: &Level, position: [f64; 3], draw: [f64; 3], diameter: f32) -> [f64; 3] {
    let min_y = f64::from(level.min_y());
    let top = f64::from(level.min_y() + level.dimension_type.logical_height - 1);
    let [x, y, z] = position;
    let spread = f64::from(diameter);
    [x + (draw[0] - 0.5) * spread, (y + (draw[1] - 0.5) * spread).java_clamp(min_y, top), z + (draw[2] - 0.5) * spread]
}

pub fn find_landing(destination: &Destination, [xx, yy, zz]: [f64; 3], invalid: impl Fn(BlockState) -> bool) -> Option<[f64; 3]> {
    let level = &destination.world.levels[destination.level];
    let ([min_x, max_x], [min_z, max_z]) = level.border.edges();
    let x = xx.max(min_x).min(max_x - BORDER_INSET);
    let z = zz.max(min_z).min(max_z - BORDER_INSET);
    let mut pos = block_pos([x, yy, z]);
    if !level.has_chunk_at(pos) {
        return None;
    }
    let mut y = yy;
    while pos[1] > level.min_y() {
        pos[1] -= 1;
        let state = level.block(pos);
        if has_tag(state, CAN_TELEPORT_TO) {
            let target = [x, y, z];
            return (!invalid(state) && is_free(destination, target, &invalid)).then_some(target);
        }
        y -= 1.0;
    }
    None
}

fn is_free(destination: &Destination, target: [f64; 3], invalid: &impl Fn(BlockState) -> bool) -> bool {
    let level = &destination.world.levels[destination.level];
    let area = destination.size.area(target);
    let liquid = |state: BlockState| !state.fluid().is_empty();
    let hard = destination.hard.free(&area);
    no_collision(destination.world, destination.level, area, Fluids::Pass)
        && hard
        && !hits_border(&level.border, target, &area)
        && !any_block(level, &area, liquid)
        && !any_block(level, &area, invalid)
}

fn any_block(level: &Level, area: &Aabb, test: impl Fn(BlockState) -> bool) -> bool {
    let from = block_pos(area.min);
    let to = block_pos(area.max);
    (from[0]..=to[0]).any(|x| (from[1]..=to[1]).any(|y| (from[2]..=to[2]).any(|z| test(level.block([x, y, z])))))
}
