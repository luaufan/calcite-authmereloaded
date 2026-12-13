use std::cmp::Ordering;

use calcite_worldgen::density_samplers::CornerSamplers;

use crate::context::Dimension;
use crate::definition::{Corners, DensityPredicate, ElementDef};
use crate::geometry::BoundingBox;

fn java_compare(value: f64, bound: f64) -> Ordering {
    match (value.is_nan(), bound.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => value.total_cmp(&bound),
    }
}

fn corners(bb: &BoundingBox, which: Corners) -> Vec<[i32; 3]> {
    let top = [[bb.max_x, bb.max_y, bb.max_z], [bb.min_x, bb.max_y, bb.max_z], [bb.max_x, bb.max_y, bb.min_z], [bb.min_x, bb.max_y, bb.min_z]];
    let bottom = [[bb.max_x, bb.min_y, bb.max_z], [bb.min_x, bb.min_y, bb.max_z], [bb.max_x, bb.min_y, bb.min_z], [bb.min_x, bb.min_y, bb.min_z]];
    match which {
        Corners::Top => top.to_vec(),
        Corners::Bottom => bottom.to_vec(),
        Corners::All => vec![top[0], top[1], bottom[0], bottom[1], top[2], top[3], bottom[2], bottom[3]],
    }
}

fn accepts(samplers: &CornerSamplers, predicate: &DensityPredicate, bb: &BoundingBox) -> bool {
    let corners = corners(&bb.inflated_by(predicate.padding), predicate.corners);
    let [min_accepted, max_accepted] = predicate.required;
    let [low, high] = predicate.acceptable;
    let mut remaining = corners.len() as i32;
    let mut accepted = 0;
    for pos in corners {
        let density = f64::from(samplers.sample_uncached(predicate.function, pos));
        remaining -= 1;
        if java_compare(density, low).is_ge() && java_compare(density, high).is_le() {
            accepted += 1;
            if accepted > max_accepted {
                return false;
            }
        }
        if accepted + remaining < min_accepted {
            return false;
        }
    }
    true
}

pub fn meets_corner_constraint(dimension: &Dimension, element: &ElementDef, bb: &BoundingBox) -> bool {
    let Some(constraint) = element.corner_constraint() else {
        return true;
    };
    let predicates = constraint.predicates.expect("pool elements carry their density predicates");
    let samplers = dimension.corners.expect("dimensions that place jigsaws carry their corner samplers");
    predicates.iter().all(|predicate| accepts(samplers, predicate, bb))
}
