use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};
use calcite_physics::SupportType;
use calcite_random::RandomSource;

use crate::feature::blocks::{HORIZONTAL, block, dist_manhattan, flag, shuffle, tag, with_flag};
use crate::feature::defs::MultifaceDef;
use crate::feature::level::{FeatureLevel, LevelReader, PosKind};
use crate::feature::survive::can_attach_to;
use crate::feature::traits::{FluidKind, can_be_replaced, fluid};

use crate::tags::BlockTag;

const UPDATE_ALL: u32 = 3;
const UPDATE_CLIENTS: u32 = 2;

#[derive(Clone, Copy)]
pub struct Spreader {
    pub block: Block,
    pub sculk: bool,
    pub same_space: bool,
}

static WATER: LazyLock<Block> = LazyLock::new(|| block("minecraft:water"));
static FIRE_TAG: LazyLock<&'static BlockTag> = LazyLock::new(|| tag("minecraft:fire"));
static SCULK_BLOCKERS: LazyLock<[Block; 3]> =
    LazyLock::new(|| ["minecraft:sculk", "minecraft:sculk_catalyst", "minecraft:moving_piston"].map(block));

fn air_or_water(state: BlockState) -> bool {
    state.is_air() || state.block() == *WATER
}

fn valid_directions(def: &MultifaceDef) -> ([Direction; 6], usize) {
    let mut directions = [Direction::Down; 6];
    let mut len = 0;
    if def.ceiling {
        directions[len] = Direction::Up;
        len += 1;
    }
    if def.floor {
        directions[len] = Direction::Down;
        len += 1;
    }
    if def.wall {
        for direction in HORIZONTAL {
            directions[len] = direction;
            len += 1;
        }
    }
    (directions, len)
}

pub fn place<L: FeatureLevel>(def: &MultifaceDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let here = region.block(origin);
    if !air_or_water(here) {
        return false;
    }
    let spreader = Spreader { block: def.block.get(), sculk: def.sculk, same_space: false };
    let (mut directions, len) = valid_directions(def);
    let directions = &mut directions[..len];
    shuffle(directions, random);
    if place_growth(def, spreader, region, (origin, PosKind::Fixed), here, random, directions) {
        return true;
    }
    let (base, base_len) = valid_directions(def);
    for &search in directions.iter() {
        let mut placements = [Direction::Down; 6];
        let mut plen = 0;
        let opp = search.opposite();
        for &direction in &base[..base_len] {
            if direction != opp {
                placements[plen] = direction;
                plen += 1;
            }
        }
        let placements = &mut placements[..plen];
        shuffle(placements, random);
        let position = search.relative(origin);
        for _ in 0..def.search_range {
            let state = region.block(position);
            if !air_or_water(state) && state.block() != spreader.block {
                break;
            }
            if place_growth(def, spreader, region, (position, PosKind::Mutable), state, random, placements) {
                return true;
            }
        }
    }
    false
}

fn place_growth<L: FeatureLevel>(
    def: &MultifaceDef,
    spreader: Spreader,
    region: &mut L,
    (position, kind): ([i32; 3], PosKind),
    old: BlockState,
    random: &mut L::Random,
    directions: &[Direction],
) -> bool {
    for &direction in directions {
        if !def.placed_on.contains(region.block(direction.relative(position))) {
            continue;
        }
        let Some(state) = spreader.state_for_placement(region, old, position, direction) else {
            return false;
        };
        region.set_block(random, position, state, UPDATE_ALL);
        region.mark_for_post_processing(position, kind);
        if random.next_float() < def.spread_chance {
            spreader.spread_toward_random_direction(region, random, state, position, direction, Some(kind));
        }
        return true;
    }
    false
}

impl Spreader {
    fn is_valid_for_placement<L: LevelReader + ?Sized>(&self, region: &L, old: BlockState, position: [i32; 3], face: Direction) -> bool {
        if old.block() == self.block && flag(old, face.name()) {
            return false;
        }
        can_attach_to(region, face, position)
    }

    pub fn state_for_placement<L: LevelReader + ?Sized>(&self, region: &L, old: BlockState, position: [i32; 3], face: Direction) -> Option<BlockState> {
        if !self.is_valid_for_placement(region, old, position, face) {
            return None;
        }
        Some(self.placed_state(old, face))
    }

    fn placed_state(&self, old: BlockState, face: Direction) -> BlockState {
        let state = if old.block() == self.block {
            old
        } else if fluid(old).is_source_of(FluidKind::Water) {
            with_flag(self.block.default_state(), "waterlogged", true)
        } else {
            self.block.default_state()
        };
        with_flag(state, face.name(), true)
    }

    fn can_be_replaced<L: LevelReader + ?Sized>(&self, region: &L, source: [i32; 3], position: [i32; 3], face: Direction, existing: BlockState) -> bool {
        let default = |existing: BlockState| {
            existing.is_air() || existing.block() == self.block || existing.block() == *WATER && fluid(existing).is_source()
        };
        if !self.sculk {
            return default(existing);
        }
        let against = region.block(face.relative(position)).block();
        if SCULK_BLOCKERS.contains(&against) {
            return false;
        }
        let behind = face.opposite().relative(source);
        if dist_manhattan(source, position) == 2 && region.face_sturdy(region.block(behind), behind, face, SupportType::Full) {
            return false;
        }
        let existing_fluid = fluid(existing);
        if !existing_fluid.is_empty() && !existing_fluid.is_source_of(FluidKind::Water) || FIRE_TAG.contains(existing.block()) {
            return false;
        }
        can_be_replaced(existing) || default(existing)
    }

    fn spread_target_with_state<L: LevelReader + ?Sized>(&self, region: &L, state: BlockState, position: [i32; 3], from: Direction, toward: Direction) -> Option<([i32; 3], Direction, BlockState)> {
        if toward.axis() == from.axis() {
            return None;
        }
        if !self.other_source(state) && !(flag(state, from.name()) && !flag(state, toward.name())) {
            return None;
        }
        let candidates = [
            (position, toward),
            (toward.relative(position), from),
            (from.relative(toward.relative(position)), toward.opposite()),
        ];
        let types = if self.same_space { 1 } else { 3 };
        candidates.into_iter().take(types).find_map(|(target, face)| {
            let existing = region.block(target);
            (self.can_be_replaced(region, position, target, face, existing) && self.is_valid_for_placement(region, existing, target, face))
                .then_some((target, face, existing))
        })
    }

    pub fn spread_target<L: LevelReader + ?Sized>(&self, region: &L, state: BlockState, position: [i32; 3], from: Direction, toward: Direction) -> Option<([i32; 3], Direction)> {
        self.spread_target_with_state(region, state, position, from, toward).map(|(target, face, _)| (target, face))
    }

    fn other_source(&self, state: BlockState) -> bool {
        self.sculk && state.block() != self.block
    }

    fn spread_toward<L: FeatureLevel>(
        &self,
        region: &mut L,
        random: &mut L::Random,
        state: BlockState,
        position: [i32; 3],
        [from, toward]: [Direction; 2],
        post: Option<PosKind>,
    ) -> bool {
        let Some((target, face, old)) = self.spread_target_with_state(region, state, position, from, toward) else {
            return false;
        };
        let spread = self.placed_state(old, face);
        if let Some(kind) = post {
            region.mark_for_post_processing(target, if target == position { kind } else { PosKind::Fixed });
        }
        region.set_block(random, target, spread, UPDATE_CLIENTS)
    }

    pub fn spread_all<L: FeatureLevel>(&self, region: &mut L, random: &mut L::Random, state: BlockState, position: [i32; 3], post: Option<PosKind>) -> usize {
        let mut count = 0;
        for from in Direction::ALL {
            if !self.other_source(state) && !flag(state, from.name()) {
                continue;
            }
            for toward in Direction::ALL {
                count += usize::from(self.spread_toward(region, random, state, position, [from, toward], post));
            }
        }
        count
    }

    pub fn spread_toward_random_direction<L: FeatureLevel>(
        &self,
        region: &mut L,
        random: &mut L::Random,
        state: BlockState,
        position: [i32; 3],
        from: Direction,
        post: Option<PosKind>,
    ) -> bool {
        let mut directions = Direction::ALL;
        shuffle(&mut directions, random);
        directions.into_iter().any(|toward| self.spread_toward(region, random, state, position, [from, toward], post))
    }

    pub fn spread_from_random_face<L: FeatureLevel>(&self, region: &mut L, random: &mut L::Random, state: BlockState, position: [i32; 3]) -> bool {
        let mut faces = Direction::ALL;
        shuffle(&mut faces, random);
        faces.into_iter().any(|from| {
            (self.other_source(state) || flag(state, from.name()))
                && self.spread_toward_random_direction(region, random, state, position, from, None)
        })
    }

    pub fn can_spread_from<L: LevelReader + ?Sized>(&self, region: &L, state: BlockState, position: [i32; 3], from: Direction) -> bool {
        Direction::ALL.into_iter().any(|toward| self.spread_target(region, state, position, from, toward).is_some())
    }
}

pub fn vines<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if !region.is_empty_block(origin) {
        return false;
    }
    for direction in Direction::ALL.into_iter().filter(|&direction| direction != Direction::Down) {
        if can_attach_to(&*region, direction, origin) {
            let vine = with_flag(block("minecraft:vine").default_state(), direction.name(), true);
            region.set_block(random, origin, vine, UPDATE_CLIENTS);
            return true;
        }
    }
    false
}
