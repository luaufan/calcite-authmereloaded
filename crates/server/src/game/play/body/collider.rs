use calcite_physics::{CollidingEntity, CollisionContext, VoxelShape, strider_liquid_shape};

use super::{Body, Physique, Y};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Collider {
    pub falling_block: bool,
    pub living: bool,
    pub walks_on_powder_snow: bool,
    pub stands_on_lava: bool,
    pub player: bool,
    pub descending: bool,
    pub held_item: Option<u32>,
    pub ignored: [Option<[i32; 3]>; 2],
}

impl Collider {
    pub fn context(&self, fall_distance: f64, bottom: f64) -> CollisionContext {
        let entity = CollidingEntity {
            fall_distance,
            falling_block: self.falling_block,
            walks_on_powder_snow: self.walks_on_powder_snow,
            living: self.living,
            stands_on_lava: self.stands_on_lava,
            liquid_shape: if self.stands_on_lava { strider_liquid_shape() } else { VoxelShape::empty() },
            player: self.player,
        };
        CollisionContext::of(entity, self.descending, bottom, self.held_item).ignoring(self.ignored)
    }
}

impl Body {
    pub fn collision_context(&self, physique: &Physique) -> CollisionContext {
        match physique.collider {
            Some(collider) => collider.context(self.fall_distance, self.position[Y]),
            None => CollisionContext::empty(),
        }
    }

    pub fn pre_move_context(&self, physique: &Physique, old_bottom: f64) -> CollisionContext {
        match physique.collider {
            Some(collider) => collider.context(self.fall_distance, old_bottom).for_placement(),
            None => CollisionContext::placement_without_entity(),
        }
    }
}
