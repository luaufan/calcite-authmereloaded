use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use crate::feature::blocks::{HORIZONTAL, above, below, dist_manhattan, try_with, valid_tree_pos};
use crate::feature::defs::RootsDef;
use crate::feature::level::FeatureLevel;
use crate::feature::tree::Grower;

impl<L: FeatureLevel> Grower<'_, L> {
    fn can_place_root(&self, roots: &RootsDef, position: [i32; 3]) -> bool {
        let state = self.level.block(position);
        valid_tree_pos(state) || roots.can_grow_through.contains(state)
    }

    fn waterlogged(&self, position: [i32; 3], state: BlockState) -> BlockState {
        let water = self.level.fluid(position).is_water();
        try_with(state, "waterlogged", if water { "true" } else { "false" })
    }

    fn place_root(&mut self, roots: &RootsDef, position: [i32; 3]) {
        if roots.muddy_roots_in.contains(self.level.block(position)) {
            let state = roots.muddy_provider.state(&mut *self.level, self.random, position);
            let state = self.waterlogged(position, state);
            self.set_root(position, state);
            return;
        }
        if !self.can_place_root(roots, position) {
            return;
        }
        let state = roots.provider.state(&mut *self.level, self.random, position);
        let state = self.waterlogged(position, state);
        self.set_root(position, state);
        if let Some((provider, chance)) = &roots.above {
            let up = above(position);
            if self.random.next_float() < *chance && self.level.block(up).is_air() {
                let state = provider.state(&mut *self.level, self.random, up);
                let state = self.waterlogged(up, state);
                self.set_root(up, state);
            }
        }
    }

    fn simulate(
        &mut self,
        roots: &RootsDef,
        position: [i32; 3],
        direction: Direction,
        origin: [i32; 3],
        found: &mut Vec<[i32; 3]>,
        layer: i32,
    ) -> bool {
        if layer == roots.max_length || found.len() > roots.max_length as usize {
            return false;
        }
        for next in self.potential_roots(roots, position, direction, origin) {
            if self.can_place_root(roots, next) {
                found.push(next);
                if !self.simulate(roots, next, direction, origin, found, layer + 1) {
                    return false;
                }
            }
        }
        true
    }

    fn potential_roots(
        &mut self,
        roots: &RootsDef,
        position: [i32; 3],
        direction: Direction,
        origin: [i32; 3],
    ) -> Vec<[i32; 3]> {
        let down = below(position);
        let next_to = direction.relative(position);
        let width = dist_manhattan(position, origin);
        let max = roots.max_width;
        if width > max - 3 && width <= max {
            if self.random.next_float() < roots.skew_chance { vec![down, below(next_to)] } else { vec![down] }
        } else if width > max || self.random.next_float() < roots.skew_chance {
            vec![down]
        } else if self.random.next_boolean() {
            vec![next_to]
        } else {
            vec![down]
        }
    }
}

pub fn place<L: FeatureLevel>(
    tree: &mut Grower<L>,
    roots: &RootsDef,
    origin: [i32; 3],
    trunk_origin: [i32; 3],
) -> bool {
    let mut column = origin;
    while column[1] < trunk_origin[1] {
        if !tree.can_place_root(roots, column) {
            return false;
        }
        column = above(column);
    }
    let mut positions = vec![below(trunk_origin)];
    for direction in HORIZONTAL {
        let start = direction.relative(trunk_origin);
        let mut found = Vec::new();
        if !tree.simulate(roots, start, direction, trunk_origin, &mut found, 0) {
            return false;
        }
        positions.extend(found);
        positions.push(start);
    }
    for position in positions {
        tree.place_root(roots, position);
    }
    true
}
