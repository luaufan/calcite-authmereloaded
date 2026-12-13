use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use crate::feature::blocks::{HORIZONTAL, above, known, offset, relative, shuffle, try_axis, valid_tree_pos};
use crate::feature::defs::{TrunkDef, TrunkKind};
use crate::feature::level::FeatureLevel;
use crate::feature::tree::{Grower, cherry, fancy};

#[derive(Clone, Copy)]
pub struct Attachment {
    pub position: [i32; 3],
    pub radius_offset: i32,
    pub double_trunk: bool,
}

impl Attachment {
    pub fn new(position: [i32; 3], radius_offset: i32, double_trunk: bool) -> Attachment {
        Attachment { position, radius_offset, double_trunk }
    }
}

pub fn random_horizontal(random: &mut impl RandomSource) -> Direction {
    HORIZONTAL[random.next_int_bounded(4) as usize]
}

impl TrunkDef {
    pub fn tree_height(&self, random: &mut impl RandomSource) -> i32 {
        self.base_height + random.next_int_bounded(self.rand_a + 1) + random.next_int_bounded(self.rand_b + 1)
    }

    pub fn valid_tree_pos(&self, state: BlockState) -> bool {
        valid_tree_pos(state)
            || matches!(&self.kind, TrunkKind::UpwardsBranching { can_grow_through, .. } if can_grow_through.contains(state))
    }

    pub fn is_free(&self, state: BlockState) -> bool {
        self.valid_tree_pos(state) || known().logs.contains(state.block())
    }
}

impl<L: FeatureLevel> Grower<'_, L> {
    pub fn place_log(&mut self, position: [i32; 3], axis: Option<Direction>) -> bool {
        if !self.def.trunk.valid_tree_pos(self.level.block(position)) {
            return false;
        }
        let state = self.def.trunk_provider.state(&mut *self.level, self.random, position);
        self.set_trunk(position, axis.map_or(state, |axis| try_axis(state, axis)));
        true
    }

    fn place_log_if_free(&mut self, position: [i32; 3]) {
        if self.def.trunk.is_free(self.level.block(position)) {
            self.place_log(position, None);
        }
    }

    pub(super) fn place_below_trunk(&mut self, position: [i32; 3]) {
        if let Some(state) = self.def.below_trunk.optional_state(&mut *self.level, self.random, position) {
            self.set_trunk(position, state);
        }
    }
}

pub fn place<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    let below = offset(origin, 0, -1, 0);
    match &tree.def.trunk.kind {
        TrunkKind::Straight { width } => {
            let width = width.sample(tree.random);
            let north_west = offset(origin, -(width - 1) / 2, 0, -(width - 1) / 2);
            let south_east = offset(origin, width / 2, 0, width / 2);
            let columns: Vec<[i32; 3]> = (north_west[2]..=south_east[2])
                .flat_map(|z| (north_west[0]..=south_east[0]).map(move |x| [x, origin[1], z]))
                .collect();
            for &column in &columns {
                tree.place_below_trunk(offset(column, 0, -1, 0));
            }
            for y in 0..height {
                for &column in &columns {
                    tree.place_log(offset(column, 0, y, 0), None);
                }
            }
            vec![Attachment::new(offset(north_west, 0, height, 0), 0, width == 2)]
        }
        TrunkKind::Forking => forking(tree, height, origin),
        TrunkKind::Giant => giant(tree, height, origin),
        TrunkKind::MegaJungle => mega_jungle(tree, height, origin),
        TrunkKind::DarkOak => dark_oak(tree, height, origin),
        TrunkKind::Fancy => fancy::place(tree, height, origin),
        TrunkKind::Bending { min_height_for_leaves, bend_length } => {
            let direction = random_horizontal(tree.random);
            let log_height = height - 1;
            let mut position = origin;
            tree.place_below_trunk(below);
            let mut attachments = Vec::new();
            for index in 0..=log_height {
                if index + 1 >= log_height + tree.random.next_int_bounded(2) {
                    position = direction.relative(position);
                }
                if valid_tree_pos(tree.level.block(position)) {
                    tree.place_log(position, None);
                }
                if index >= *min_height_for_leaves {
                    attachments.push(Attachment::new(position, 0, false));
                }
                position = above(position);
            }
            let length = bend_length.sample(tree.random);
            for _ in 0..=length {
                if valid_tree_pos(tree.level.block(position)) {
                    tree.place_log(position, None);
                }
                attachments.push(Attachment::new(position, 0, false));
                position = direction.relative(position);
            }
            attachments
        }
        TrunkKind::UpwardsBranching { .. } => upwards_branching(tree, height, origin),
        TrunkKind::Cherry { .. } => cherry::place(tree, height, origin),
        TrunkKind::Poplar { above_branches, branch_amount } => {
            tree.place_below_trunk(below);
            let up_to_branches = height - above_branches.sample(tree.random);
            for y in 0..height {
                let log = offset(origin, 0, y, 0);
                tree.place_log(log, None);
                let mut all = Direction::ALL;
                shuffle(&mut all, tree.random);
                if up_to_branches - 1 == y {
                    let branches = branch_amount.sample(tree.random);
                    for &direction in all.iter().filter(|direction| direction.is_horizontal()).take(branches as usize) {
                        tree.place_log(direction.relative(log), Some(direction));
                    }
                }
            }
            vec![Attachment::new(offset(origin, 0, up_to_branches, 0), 0, false)]
        }
    }
}

fn forking<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    tree.place_below_trunk(offset(origin, 0, -1, 0));
    let mut attachments = Vec::new();
    let lean = random_horizontal(tree.random);
    let lean_height = height - tree.random.next_int_bounded(4) - 1;
    let mut lean_steps = 3 - tree.random.next_int_bounded(3);
    let [mut x, _, mut z] = origin;
    let mut top = None;
    for dy in 0..height {
        let y = origin[1] + dy;
        if dy >= lean_height && lean_steps > 0 {
            [x, _, z] = lean.relative([x, 0, z]);
            lean_steps -= 1;
        }
        if tree.place_log([x, y, z], None) {
            top = Some(y + 1);
        }
    }
    if let Some(top) = top {
        attachments.push(Attachment::new([x, top, z], 1, false));
    }
    [x, _, z] = origin;
    let branch = random_horizontal(tree.random);
    if branch != lean {
        let start = lean_height - tree.random.next_int_bounded(2) - 1;
        let mut steps = 1 + tree.random.next_int_bounded(3);
        let mut top = None;
        let mut dy = start;
        while dy < height && steps > 0 {
            if dy >= 1 {
                let y = origin[1] + dy;
                [x, _, z] = branch.relative([x, 0, z]);
                if tree.place_log([x, y, z], None) {
                    top = Some(y + 1);
                }
            }
            dy += 1;
            steps -= 1;
        }
        if let Some(top) = top {
            attachments.push(Attachment::new([x, top, z], 0, false));
        }
    }
    attachments
}

fn giant<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    let below = offset(origin, 0, -1, 0);
    for [dx, dz] in [[0, 0], [1, 0], [0, 1], [1, 1]] {
        tree.place_below_trunk(offset(below, dx, 0, dz));
    }
    for dy in 0..height {
        tree.place_log_if_free(offset(origin, 0, dy, 0));
        if dy < height - 1 {
            tree.place_log_if_free(offset(origin, 1, dy, 0));
            tree.place_log_if_free(offset(origin, 1, dy, 1));
            tree.place_log_if_free(offset(origin, 0, dy, 1));
        }
    }
    vec![Attachment::new(offset(origin, 0, height, 0), 0, true)]
}

fn mega_jungle<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    let mut attachments = giant(tree, height, origin);
    let mut branch_height = height - 2 - tree.random.next_int_bounded(4);
    while branch_height > height / 2 {
        let angle = tree.random.next_float() * std::f32::consts::TAU;
        let (mut bx, mut bz) = (0, 0);
        for step in 0..5 {
            bx = (1.5 + calcite_java::mth::cos(f64::from(angle)) * step as f32) as i32;
            bz = (1.5 + calcite_java::mth::sin(f64::from(angle)) * step as f32) as i32;
            tree.place_log(offset(origin, bx, branch_height - 3 + step / 2, bz), None);
        }
        attachments.push(Attachment::new(offset(origin, bx, branch_height, bz), -2, false));
        branch_height -= 2 + tree.random.next_int_bounded(4);
    }
    attachments
}

fn dark_oak<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    let mut attachments = Vec::new();
    let below = offset(origin, 0, -1, 0);
    for [dx, dz] in [[0, 0], [1, 0], [0, 1], [1, 1]] {
        tree.place_below_trunk(offset(below, dx, 0, dz));
    }
    let lean = random_horizontal(tree.random);
    let lean_height = height - tree.random.next_int_bounded(4);
    let mut lean_steps = 2 - tree.random.next_int_bounded(3);
    let [x, y, z] = origin;
    let (mut tx, mut tz) = (x, z);
    let top = y + height - 1;
    for dy in 0..height {
        if dy >= lean_height && lean_steps > 0 {
            [tx, _, tz] = lean.relative([tx, 0, tz]);
            lean_steps -= 1;
        }
        let position = [tx, y + dy, tz];
        let state = tree.level.block(position);
        if state.is_air() || known().leaves.contains(state.block()) {
            tree.place_log(position, None);
            tree.place_log(offset(position, 1, 0, 0), None);
            tree.place_log(offset(position, 0, 0, 1), None);
            tree.place_log(offset(position, 1, 0, 1), None);
        }
    }
    attachments.push(Attachment::new([tx, top, tz], 0, true));
    for ox in -1..=2 {
        for oz in -1..=2 {
            if (!(0..=1).contains(&ox) || !(0..=1).contains(&oz)) && tree.random.next_int_bounded(3) <= 0 {
                let length = tree.random.next_int_bounded(3) + 2;
                for branch in 0..length {
                    tree.place_log([x + ox, top - branch - 1, z + oz], None);
                }
                attachments.push(Attachment::new([x + ox, top, z + oz], 0, false));
            }
        }
    }
    attachments
}

fn upwards_branching<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    let TrunkKind::UpwardsBranching { extra_branch_steps, branch_chance, extra_branch_length, .. } =
        &tree.def.trunk.kind
    else {
        unreachable!("only upwards branching trunks branch upwards")
    };
    let mut attachments = Vec::new();
    for dy in 0..height {
        let y = origin[1] + dy;
        let log = [origin[0], y, origin[2]];
        if tree.place_log(log, None) && dy < height - 1 && tree.random.next_float() < *branch_chance {
            let direction = random_horizontal(tree.random);
            let length = extra_branch_length.sample(tree.random);
            let start = 0.max(length - extra_branch_length.sample(tree.random) - 1);
            let steps = extra_branch_steps.sample(tree.random);
            branch_upwards(tree, &mut attachments, height, log, direction, start, steps);
        }
        if dy == height - 1 {
            attachments.push(Attachment::new([origin[0], y + 1, origin[2]], 0, false));
        }
    }
    attachments
}

fn branch_upwards<L: FeatureLevel>(
    tree: &mut Grower<L>,
    attachments: &mut Vec<Attachment>,
    height: i32,
    log: [i32; 3],
    direction: Direction,
    start: i32,
    mut steps: i32,
) {
    let current = log[1];
    let mut top = current + start;
    let [mut x, _, mut z] = log;
    let mut index = start;
    while index < height && steps > 0 {
        if index >= 1 {
            let y = current + index;
            [x, _, z] = direction.relative([x, 0, z]);
            top = y;
            if tree.place_log([x, y, z], None) {
                top += 1;
            }
            attachments.push(Attachment::new([x, y, z], 0, false));
        }
        index += 1;
        steps -= 1;
    }
    if top - current > 1 {
        let foliage = [x, top, z];
        attachments.push(Attachment::new(foliage, 0, false));
        attachments.push(Attachment::new(relative(foliage, Direction::Down, 2), 0, false));
    }
}
