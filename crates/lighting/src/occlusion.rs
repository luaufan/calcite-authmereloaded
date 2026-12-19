use calcite_data::{BlockState, LightProperties, light_faces_occlude};

use crate::pos::Direction;

const FULLY_OCCLUDED: u8 = 16;

pub fn has_different_light_properties(old: BlockState, new: BlockState) -> bool {
    if old == new {
        return false;
    }
    let (old, new) = (old.light(), new.light());
    new.dampening() != old.dampening() || new.emission() != old.emission() || new.uses_shape() || old.uses_shape()
}

pub fn light_dampening_into(from: BlockState, to: BlockState, direction: Direction) -> u8 {
    let (from, to) = (from.light(), to.light());
    if shape_occludes(from, to, direction) { FULLY_OCCLUDED } else { to.dampening() }
}

#[inline(always)]
pub(crate) fn opacity(state: LightProperties) -> u8 {
    state.dampening().max(1)
}

#[inline(always)]
pub(crate) fn shape_occludes(from: LightProperties, to: LightProperties, direction: Direction) -> bool {
    if from.shape() == 0 && to.shape() == 0 {
        return false;
    }
    let from_face = from.face(direction.ordinal());
    let to_face = to.face(direction.opposite().ordinal());
    (from_face != 0 || to_face != 0) && light_faces_occlude(direction.axis(), from_face, to_face)
}

#[inline(always)]
pub(crate) fn is_edge_occluded(top: BlockState, bottom: BlockState) -> bool {
    let bottom = bottom.light();
    bottom.dampening() != 0 || shape_occludes(top.light(), bottom, Direction::Down)
}
