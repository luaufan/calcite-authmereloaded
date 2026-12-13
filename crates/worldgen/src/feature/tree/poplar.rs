use calcite_data::Direction;
use calcite_random::RandomSource;

use crate::feature::blocks::{offset, try_axis};
use crate::feature::level::FeatureLevel;
use crate::feature::tree::Grower;

struct Crown {
    height: i32,
    flip: bool,
    double_trunk: bool,
    side_hole: f32,
}

impl Crown {
    fn partial(&self, y: i32) -> bool {
        self.height - 1 == y || self.height - 2 == y
    }

    fn corner_cut(&self, dx: i32, dz: i32, radius: i32, partial: bool) -> i32 {
        let small_corner =
            if self.flip { dx > 0 && dz > 0 || dz < 0 && dx < 0 } else { dx > 0 && dz < 0 || dz > 0 && dx < 0 };
        if small_corner {
            radius - 1
        } else if partial {
            radius + 1
        } else {
            radius
        }
    }

    fn cells(&self, radius: i32) -> impl Iterator<Item = (i32, i32)> {
        let extra = i32::from(self.double_trunk);
        (-radius..=radius + extra).flat_map(move |dx| (-radius..=radius + extra).map(move |dz| (dx, dz)))
    }
}

fn within(radius: i32, dx: i32, dz: i32, cut: i32, extra: i32) -> bool {
    dx + dz <= radius * 2 - (cut + extra)
}

impl<L: FeatureLevel> Grower<'_, L> {
    fn poplar_row(&mut self, crown: &Crown, origin: [i32; 3], radius: i32, y: i32) {
        for (dx, dz) in crown.cells(radius) {
            let partial = crown.partial(y);
            let cut = crown.corner_cut(dx, dz, radius, partial);
            let (abs_dx, abs_dz) = (dx.abs(), dz.abs());
            if partial && (abs_dx == radius || abs_dz == radius) {
                continue;
            }
            let extra = i32::from(self.random.next_float() <= crown.side_hole);
            if within(radius, abs_dx, abs_dz, cut, extra) {
                self.try_place_leaf(offset(origin, dx, y, dz));
            }
        }
    }

    fn replace_leaves_with_log(&mut self, crown: &Crown, origin: [i32; 3], radius: i32, y: i32) {
        for (dx, dz) in crown.cells(radius) {
            let (abs_dx, abs_dz) = (dx.abs(), dz.abs());
            let cut = crown.corner_cut(dx, dz, radius, crown.partial(y));
            let on_axis = abs_dz == 0 && radius - abs_dx >= 4 || abs_dx == 0 && radius - abs_dz >= 4;
            if !within(radius, abs_dx, abs_dz, cut, 2) || !on_axis {
                continue;
            }
            let position = offset(origin, dx, y, dz);
            let axis = if abs_dz == 0 { Direction::East } else { Direction::South };
            let leaves = self.def.foliage_provider.state(&mut *self.level, self.random, position);
            if self.level.block(position) == leaves {
                let log = self.def.trunk_provider.state(&mut *self.level, self.random, position);
                self.set_foliage(position, try_axis(log, axis));
            }
        }
    }
}

pub fn create<L: FeatureLevel>(
    tree: &mut Grower<L>,
    origin: [i32; 3],
    radius: i32,
    height: i32,
    double_trunk: bool,
    side_hole: f32,
) {
    let crown = Crown { height, flip: tree.random.next_boolean(), double_trunk, side_hole };
    tree.poplar_row(&crown, origin, radius - 2, height - 1);
    tree.poplar_row(&crown, origin, radius - 1, height - 2);
    tree.poplar_row(&crown, origin, radius - 1, height - 3);
    for y in (1..=height - 4).rev() {
        tree.poplar_row(&crown, origin, radius, y);
    }
    tree.replace_leaves_with_log(&crown, origin, radius, height - 4);
    tree.poplar_row(&crown, origin, radius - 1, 0);
    tree.poplar_row(&crown, origin, (radius - 2).clamp(1, 2), -1);
}
