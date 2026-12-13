use crate::feature::edges::{Bounds, VoxelShape, update_shape_at_edge};
use crate::feature::shape::UPDATE_SHAPE_ORDER;
use crate::template::level::TemplateLevel;

const UPDATE_NEIGHBORS: u32 = 1;
const UPDATE_KNOWN_SHAPE: u32 = 16;

pub struct Placed {
    pub pos: [i32; 3],
    pub has_tag: bool,
}

pub fn update_placed<L: TemplateLevel>(level: &mut L, random: &mut L::Random, placed: &[Placed], known_shape: bool, flags: u32) {
    if placed.is_empty() {
        return;
    }
    if !known_shape {
        let mut bounds = Bounds::empty();
        placed.iter().for_each(|block| bounds.include(block.pos));
        let mut shape = VoxelShape::new(bounds.size());
        placed.iter().for_each(|block| shape.fill(bounds.local(block.pos)));
        update_shape_at_edge(level, random, flags, &shape, bounds.min());
    }
    for block in placed {
        if !known_shape {
            update_from_neighbour_shapes(level, random, block.pos, flags);
        }
        if block.has_tag {
            level.set_changed(block.pos);
        }
    }
}

fn update_from_neighbour_shapes<L: TemplateLevel>(level: &mut L, random: &mut L::Random, pos: [i32; 3], flags: u32) {
    let state = level.loading_block(pos);
    let mut updated = state;
    for direction in UPDATE_SHAPE_ORDER {
        let neighbor = level.loading_block(direction.relative(pos));
        updated = level.update_shape(random, updated, pos, direction, neighbor);
    }
    if updated != state {
        level.set_block(random, pos, updated, flags & !UPDATE_NEIGHBORS | UPDATE_KNOWN_SHAPE);
    }
    level.update_neighbors_at(random, pos, updated.block());
}
