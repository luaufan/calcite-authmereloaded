use calcite_physics::{Aabb, CollisionContext};

use super::entity::{Behavior, Entity};
use crate::physics::{Dimensions, free_position};
use crate::world::Level;

const SIZE_MARGIN: f64 = 1.0e-6;

fn around([x, y, z]: [f64; 3], [dx, dy, dz]: [f64; 3]) -> Aabb {
    Aabb::new([x - dx / 2.0, y - dy / 2.0, z - dz / 2.0], [x + dx / 2.0, y + dy / 2.0, z + dz / 2.0])
}

pub fn fudge_position_after_size_change(level: &Level, entity: &mut Entity, previous: Dimensions) -> bool {
    let fudged = fudged_position(level, &entity.collision_context(), entity.body.position, (previous, entity.size()));
    if let Some(position) = fudged {
        entity.body.set_position(position);
    }
    fudged.is_some()
}

pub fn fudged_position(level: &Level, context: &CollisionContext, [x, y, z]: [f64; 3], (previous, now): (Dimensions, Dimensions)) -> Option<[f64; 3]> {
    let center = [x, y + f64::from(previous.height) / 2.0, z];
    let width_delta = f64::from((now.width - previous.width).max(0.0)) + SIZE_MARGIN;
    let height_delta = f64::from((now.height - previous.height).max(0.0)) + SIZE_MARGIN;
    let (width, height) = (f64::from(now.width), f64::from(now.height));
    let allowed = around(center, [width_delta, height_delta, width_delta]);
    if let Some([x, y, z]) = free_position(level, context, &allowed, center, [width, height, width]) {
        return Some([x, y - height / 2.0, z]);
    }
    if now.width > previous.width && now.height > previous.height {
        let flat = around(center, [width_delta, SIZE_MARGIN, width_delta]);
        let previous_height = f64::from(previous.height);
        if let Some([x, y, z]) = free_position(level, context, &flat, center, [width, previous_height, width]) {
            return Some([x, y - previous_height / 2.0 + SIZE_MARGIN, z]);
        }
    }
    None
}

const SMALL_LIMIT: f32 = 4.0;

pub fn outgrew(old: Dimensions, new: Dimensions) -> bool {
    let small = new.width <= SMALL_LIMIT && new.height <= SMALL_LIMIT;
    small && (new.width > old.width || new.height > old.height)
}

pub fn refit(entity: &mut Entity, level: &Level, old: Dimensions) {
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.living.applied_scale = mob.living.attributes.scale();
    }
    if !entity.first_tick && !entity.no_physics && !super::mob::is_cube(entity) && outgrew(old, entity.size()) {
        fudge_position_after_size_change(level, entity, old);
    }
}
