use calcite_nbt::Tag;

use crate::fix::FixFn;
use crate::layout::Ty;
use crate::tag::{get_mut, remove};

const CLEARED_HEIGHTMAPS: [&str; 4] = ["WORLD_SURFACE", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"];

pub fn register(out: &mut Vec<(u32, FixFn)>) {
    out.push((51380, |cx| cx.each(Ty::Chunk, clear_heightmaps)));
}

fn clear_heightmaps(chunk: &mut Tag) {
    let Some(heightmaps) = get_mut(chunk, "Heightmaps") else { return };
    for name in CLEARED_HEIGHTMAPS {
        remove(heightmaps, name);
    }
}
