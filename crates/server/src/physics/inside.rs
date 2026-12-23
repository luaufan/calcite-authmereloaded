use std::sync::LazyLock;

use calcite_data::{Block, BlockState, FluidType, InsideRule, InsideShape};
use calcite_physics::{
    Aabb, CollisionContext, FluidState, VoxelShape, axis_step_order, blocks_intersected_between, box_shape, collided_along_vector,
    collision_shape, on_pos_below, or, outline_shape,
};
use calcite_world::Chunk;

use super::Dimensions;
use super::level::LevelView;
use crate::world::portal_kind::resets_player_fall;
use crate::world::recall::Recall;
use crate::world::{BlockIntersection, ChunkState, World};

const MAX_ITERATIONS: i32 = 16;
const DEFLATE: f32 = 1.0e-5;
const MAX_MOVEMENTS: usize = 100;
const FAR: f64 = 0.999_990_000_000_252_6;
const SAME_END: f32 = 9.999_999_4e-11;
const CURSOR_CAPACITY: usize = 8;
const LEGACY_OFFSET: f32 = 0.2;
const REACH: f64 = 1.0e-4;

static WATER_SOURCE: LazyLock<BlockState> = LazyLock::new(|| Block::from_name("minecraft:water").expect("water is a vanilla block").default_state());

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub original: Option<[f64; 3]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Intersection {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub step: i32,
    pub block: bool,
    pub fluid: bool,
    pub precise: bool,
    pub centered: bool,
    pub cursor: [i32; 3],
}

impl Intersection {
    fn inert(&self) -> bool {
        !self.fluid && !self.centered && self.state.block().inside_rule() == InsideRule::None
    }
}

#[derive(Clone)]
pub struct StillKey {
    position: [f64; 3],
    support: Option<[i32; 3]>,
    movements: Vec<Movement>,
    size: Dimensions,
    context: CollisionContext,
}

#[derive(Clone)]
pub struct Footing {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub intersections: Vec<Intersection>,
}

pub type InsideMemo = Option<Box<Recall<StillKey, Footing>>>;

#[derive(Default)]
pub struct Crossing {
    pub resets_fall: bool,
    pub fluids: Vec<FluidType>,
}

pub struct Walker<'a> {
    pub world: &'a World,
    pub level: usize,
    pub size: Dimensions,
    pub context: &'a CollisionContext,
}

pub fn record_movement(movements: &mut Vec<Movement>, movement: Movement) {
    if movements.len() >= MAX_MOVEMENTS {
        let first = movements.remove(0);
        let second = movements.remove(0);
        movements.insert(0, Movement { from: first.from, to: second.to, original: None });
    }
    movements.push(movement);
}

pub fn final_movements(mut movements: Vec<Movement>, old: [f64; 3], position: [f64; 3]) -> Vec<Movement> {
    match movements.last() {
        None => movements.push(Movement { from: old, to: position, original: None }),
        Some(last) => {
            let gap: f64 = (0..3).map(|axis| (last.to[axis] - position[axis]) * (last.to[axis] - position[axis])).sum();
            if gap > f64::from(SAME_END) {
                movements.push(Movement { from: last.to, to: position, original: None });
            }
        }
    }
    movements
}

struct Swept {
    min: [f64; 3],
    max: [f64; 3],
}

impl Swept {
    fn of(size: Dimensions, movements: &[Movement]) -> Option<Swept> {
        let mut areas = movements.iter().flat_map(|movement| [movement.from, movement.to]).map(|position| size.area(position));
        let first = areas.next()?;
        Some(areas.fold(Swept { min: first.min, max: first.max }, |swept, area| Swept {
            min: [0, 1, 2].map(|axis| swept.min[axis].min(area.min[axis])),
            max: [0, 1, 2].map(|axis| swept.max[axis].max(area.max[axis])),
        }))
    }

    fn chunk(&self) -> Option<(i32, i32)> {
        let chunk = |corner: [f64; 3], margin: i32| ((corner[0].floor() as i32 + margin) >> 4, (corner[2].floor() as i32 + margin) >> 4);
        let low = chunk(self.min, -1);
        (low == chunk(self.max, 1)).then_some(low)
    }

    fn is_quiet(&self, chunk: &Chunk) -> bool {
        let lowest = chunk.min_y >> 4;
        let (low, high) = (self.min[1].floor() as i32 - 1, self.max[1].floor() as i32 + 1);
        !((low >> 4)..=(high >> 4)).any(|section| {
            usize::try_from(section - lowest).ok().and_then(|index| chunk.sections.get(index)).is_some_and(|section| section.has_inside_effects())
        })
    }

    fn is_submerged(&self, chunk: &Chunk) -> bool {
        let low = self.min.map(|value| (value - REACH).floor() as i32);
        let high = self.max.map(|value| (value + REACH).floor() as i32);
        (low[1]..=high[1] + 1).all(|y| {
            (low[2]..=high[2]).all(|z| (low[0]..=high[0]).all(|x| chunk.block((x & 15) as usize, y, (z & 15) as usize) == *WATER_SOURCE))
        })
    }

    fn in_water(&self) -> Intersection {
        let pos = self.min.map(|value| value.floor() as i32);
        Intersection { pos, state: *WATER_SOURCE, step: 0, block: true, fluid: true, precise: true, centered: false, cursor: pos }
    }
}

impl Walker<'_> {
    pub fn footing(&self, (position, support): ([f64; 3], Option<[i32; 3]>), movements: &[Movement]) -> Footing {
        self.footing_with((position, support), || self.intersections(movements))
    }

    fn footing_with(&self, (position, support): ([f64; 3], Option<[i32; 3]>), intersections: impl FnOnce() -> Vec<Intersection>) -> Footing {
        let block = |pos: [i32; 3]| self.world.block_state(self.level, pos);
        let pos = on_pos_below(position, support, LEGACY_OFFSET, block);
        Footing { pos, state: block(pos), intersections: intersections() }
    }

    pub fn remembered_footing(&self, (position, support): ([f64; 3], Option<[i32; 3]>), movements: &[Movement], memo: &mut InsideMemo) -> Footing {
        let level = &self.world.levels[self.level];
        let still = movements.iter().all(|movement| movement.from == movement.to);
        if !still || level.watches_block_intersections() {
            return self.footing_with((position, support), || self.lively_intersections(movements));
        }
        let known = |key: &StillKey| key.position == position && key.support == support && key.movements == movements && key.size == self.size && key.context.same(self.context);
        let key = || StillKey { position, support, movements: movements.to_vec(), size: self.size, context: self.context.clone() };
        level.recall_if(memo, known, key, || {
            self.footing_with((position, support), || {
                let found = self.lively_intersections(movements);
                if found.iter().all(Intersection::inert) { Vec::new() } else { found }
            })
        })
    }

    fn lively_intersections(&self, movements: &[Movement]) -> Vec<Intersection> {
        let level = &self.world.levels[self.level];
        let Some(swept) = Swept::of(self.size, movements).filter(|_| !level.watches_block_intersections()) else {
            return self.intersections(movements);
        };
        let Some(key) = swept.chunk() else {
            return self.intersections(movements);
        };
        let ChunkState::Loaded(chunk) = self.world.chunk(self.level, key.0, key.1) else {
            return self.intersections(movements);
        };
        let found = if swept.is_quiet(chunk) { Vec::new() } else if swept.is_submerged(chunk) { vec![swept.in_water()] } else { return self.intersections(movements) };
        level.touch_chunk(key);
        found
    }

    pub fn intersections(&self, movements: &[Movement]) -> Vec<Intersection> {
        let mut visited = Vec::new();
        let mut inside = Vec::new();
        for movement in movements {
            let delta = [0, 1, 2].map(|axis| movement.to[axis] - movement.from[axis]);
            let mut left = MAX_ITERATIONS;
            match movement.original {
                Some(original) if delta.iter().map(|value| value * value).sum::<f64>() > 0.0 => {
                    let mut pos = movement.from;
                    for axis in axis_step_order(original) {
                        if delta[axis] != 0.0 {
                            let mut to = pos;
                            to[axis] += delta[axis];
                            left -= self.walk((pos, to), left, &mut visited, &mut inside);
                            pos = to;
                        }
                    }
                }
                _ => left -= self.walk((movement.from, movement.to), MAX_ITERATIONS, &mut visited, &mut inside),
            }
            if left <= 0 {
                self.walk((movement.to, movement.to), 1, &mut visited, &mut inside);
            }
        }
        inside
    }

    fn walk(&self, (from, to): ([f64; 3], [f64; 3]), max: i32, visited: &mut Vec<[i32; 3]>, inside: &mut Vec<Intersection>) -> i32 {
        let view = LevelView { world: self.world, level: self.level };
        let at_target = self.size.area(to).deflate(f64::from(DEFLATE));
        let distance: f64 = (0..3).map(|axis| (to[axis] - from[axis]) * (to[axis] - from[axis])).sum();
        let far = distance > FAR * FAR;
        let start = self.size.area(from);
        let travel = [0, 1, 2].map(|axis| to[axis] - from[axis]);
        let mut iterations = 0;
        let mut cursors = Vec::with_capacity(CURSOR_CAPACITY);
        let found = inside.len();
        let mut loops = Vec::new();
        let level = &self.world.levels[self.level];
        let debug = level.watches_block_intersections();
        blocks_intersected_between(from, to, &at_target, &mut |pos, step, cursor| {
            if step >= max {
                return false;
            }
            iterations = step;
            let state = view.world.block_state(view.level, pos);
            if state.is_air() {
                if debug {
                    level.note_block_intersection(pos, BlockIntersection::InAir);
                }
                return true;
            }
            let block = match state.block().inside_shape() {
                InsideShape::Block => true,
                InsideShape::Outline => {
                    let shape = outline_shape(state, &view, pos, &CollisionContext::empty()).moved_to_block(pos);
                    collided_along_vector(&start, travel, shape.boxes())
                }
                InsideShape::PowderSnow => {
                    let shape = collision_shape(state, &view, pos, self.context);
                    shape.is_empty() || shape.is_block() || collided_along_vector(&start, travel, shape.moved_to_block(pos).boxes())
                }
                InsideShape::Boxes => {
                    let parts = state.inside_boxes().iter().map(|part| {
                        Aabb::new([part[0], part[1], part[2]], [part[3], part[4], part[5]]).moved_to_block(pos)
                    });
                    collided_along_vector(&start, travel, parts)
                }
            };
            let fluid = FluidState::of(state)
                .area(&view, pos)
                .is_some_and(|area| collided_along_vector(&start, travel, [area]));
            if (block || fluid) && !visited.contains(&pos) {
                visited.push(pos);
                let precise = far || at_target.intersects(&Aabb::of_block(pos));
                let centered = block && state.resets_fall_damage() && self.inside_shape(&view, state, pos).clip(from, to, pos).is_some();
                inside.push(Intersection { pos, state, step, block, fluid, precise, centered, cursor: pos });
                loops.push(cursor);
                if debug {
                    level.note_block_intersection(pos, if fluid { BlockIntersection::InFluid } else { BlockIntersection::InBlock });
                }
            }
            true
        }, &mut cursors);
        for (intersection, cursor) in inside[found..].iter_mut().zip(loops) {
            intersection.cursor = cursors[cursor];
        }
        iterations + 1
    }

    pub fn crossing(&self, (from, to): ([f64; 3], [f64; 3]), instant_nether_portals: bool) -> Crossing {
        let view = LevelView { world: self.world, level: self.level };
        let start = self.size.area(from);
        let travel = [0, 1, 2].map(|axis| to[axis] - from[axis]);
        let mut crossing = Crossing::default();
        let mut cursors = Vec::with_capacity(CURSOR_CAPACITY);
        blocks_intersected_between(from, to, &self.size.area(to), &mut |pos, _, _| {
            let state = view.world.block_state(view.level, pos);
            if resets_player_fall(state, instant_nether_portals) || state.resets_fall_damage() && self.inside_shape(&view, state, pos).clip(from, to, pos).is_some() {
                crossing.resets_fall = true;
            }
            if FluidState::of(state).area(&view, pos).is_some_and(|area| collided_along_vector(&start, travel, [area])) {
                crossing.fluids.push(state.fluid_state().kind());
            }
            true
        }, &mut cursors);
        crossing
    }

    fn inside_shape(&self, view: &LevelView, state: BlockState, pos: [i32; 3]) -> VoxelShape {
        match state.block().inside_shape() {
            InsideShape::Block => VoxelShape::block(),
            InsideShape::Outline => outline_shape(state, view, pos, &CollisionContext::empty()),
            InsideShape::PowderSnow => collision_shape(state, view, pos, self.context),
            InsideShape::Boxes => state.inside_boxes().iter().fold(VoxelShape::empty(), |shape, part| {
                or(&shape, &box_shape([part[0], part[1], part[2]], [part[3], part[4], part[5]]))
            }),
        }
    }
}
