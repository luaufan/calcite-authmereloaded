use calcite_data::BlockState;
use calcite_physics::{Aabb, BlockCollisions, BlockEntityShape, BlockGetter, BoxShape, CollisionContext, CollisionGetter, SectionShapes, VoxelShape};
use calcite_world::Chunk;

use crate::world::interaction::{border_shape, close_to_border, hits_border};
use crate::world::recall::Recall;
use crate::world::{Level, World};

static WITHOUT_FLUIDS: CollisionContext = CollisionContext::Empty { fluids: false };
static WITH_FLUIDS: CollisionContext = CollisionContext::Empty { fluids: true };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fluids {
    Pass,
    Collide,
}

impl Fluids {
    fn context(self) -> &'static CollisionContext {
        match self {
            Fluids::Pass => &WITHOUT_FLUIDS,
            Fluids::Collide => &WITH_FLUIDS,
        }
    }
}

#[derive(Clone, Copy)]
pub struct LevelView<'a> {
    pub world: &'a World,
    pub level: usize,
}

impl BlockGetter for LevelView<'_> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        self.world.block_state(self.level, pos)
    }

    fn block_entity_shape(&self, pos: [i32; 3]) -> Option<BlockEntityShape> {
        self.world.levels[self.level].block_entity_collision(pos)
    }
}

impl<'a> CollisionGetter for LevelView<'a> {
    type Chunk = ChunkView<'a>;

    fn chunk_for_collisions(&self, chunk_x: i32, chunk_z: i32) -> Option<ChunkView<'a>> {
        self.world.levels[self.level].chunk_without_loading(chunk_x, chunk_z).map(ChunkView)
    }
}

impl BlockGetter for Level {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        self.block(pos)
    }

    fn block_entity_shape(&self, pos: [i32; 3]) -> Option<BlockEntityShape> {
        self.block_entity_collision(pos)
    }
}

#[derive(Clone, Copy)]
pub struct LoadedLevel<'a>(pub &'a Level);

impl BlockGetter for LoadedLevel<'_> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        self.0.block(pos)
    }

    fn block_entity_shape(&self, pos: [i32; 3]) -> Option<BlockEntityShape> {
        self.0.block_entity_collision(pos)
    }
}

impl<'a> CollisionGetter for LoadedLevel<'a> {
    type Chunk = ChunkView<'a>;

    fn chunk_for_collisions(&self, chunk_x: i32, chunk_z: i32) -> Option<ChunkView<'a>> {
        self.0.chunk_without_loading(chunk_x, chunk_z).map(ChunkView)
    }
}

#[derive(Clone, Copy)]
pub struct ChunkView<'a>(&'a Chunk);

impl BlockGetter for ChunkView<'_> {
    fn block_state(&self, [x, y, z]: [i32; 3]) -> BlockState {
        self.0.block((x & 15) as usize, y, (z & 15) as usize)
    }

    fn section_shapes(&self, y: i32) -> SectionShapes {
        let section = usize::try_from((y - self.0.min_y) >> 4).ok().and_then(|index| self.0.sections.get(index));
        match section {
            None => SectionShapes::Air,
            Some(section) if section.has_only_air() => SectionShapes::Air,
            Some(section) if !section.has_odd_shapes() => SectionShapes::Plain,
            Some(_) => SectionShapes::Any,
        }
    }
}

pub struct Mover<'a> {
    pub world: &'a World,
    pub level: usize,
    pub area: Aabb,
    pub on_ground: bool,
    pub max_up_step: f32,
    pub support: Option<[i32; 3]>,
    pub others: &'a [Aabb],
    pub context: &'a CollisionContext,
}

const ENTITY_COLLISION_MARGIN: f64 = 1.0e-7;
const NEW_COLLISION_MARGIN: f32 = 1.0e-5;

pub fn collide(mover: &Mover, movement: [f64; 3]) -> [f64; 3] {
    let entity_colliders = entity_colliders(mover.area.expand_towards(movement), mover.others);
    let border = &mover.world.levels[mover.level].border;
    let position = mover.area.center();
    let near_border = |area: &Aabb| close_to_border(border, position, area).then(|| border_shape(border));
    let mover = calcite_physics::Mover {
        getter: LevelView { world: mover.world, level: mover.level },
        context: mover.context,
        area: mover.area,
        on_ground: mover.on_ground,
        max_up_step: mover.max_up_step,
        support: mover.support,
        entity_colliders: &entity_colliders,
        border: Some(&near_border),
    };
    calcite_physics::collide(&mover, movement)
}

#[derive(Clone)]
pub struct CollideKey {
    area: Aabb,
    movement: [f64; 3],
    on_ground: bool,
    max_up_step: u32,
    support: Option<[i32; 3]>,
    context: CollisionContext,
    touched: Vec<Aabb>,
    edges: ([f64; 2], [f64; 2]),
}

fn same_box(first: &Aabb, second: &Aabb) -> bool {
    same_bits(&first.min, &second.min) && same_bits(&first.max, &second.max)
}

impl CollideKey {
    fn of(mover: &Mover, movement: [f64; 3], edges: ([f64; 2], [f64; 2])) -> CollideKey {
        CollideKey {
            area: mover.area,
            movement,
            on_ground: mover.on_ground,
            max_up_step: mover.max_up_step.to_bits(),
            support: mover.support,
            context: mover.context.clone(),
            touched: touched(&mover.area.expand_towards(movement), mover.others).copied().collect(),
            edges,
        }
    }

    fn holds(&self, mover: &Mover, movement: [f64; 3], edges: ([f64; 2], [f64; 2])) -> bool {
        same_box(&self.area, &mover.area)
            && same_bits(&self.movement, &movement)
            && self.on_ground == mover.on_ground
            && self.max_up_step == mover.max_up_step.to_bits()
            && self.support == mover.support
            && self.edges.0.map(f64::to_bits) == edges.0.map(f64::to_bits)
            && self.edges.1.map(f64::to_bits) == edges.1.map(f64::to_bits)
            && self.touches_same(touched(&mover.area.expand_towards(movement), mover.others))
            && self.context.same(mover.context)
    }

    fn touches_same<'a>(&self, mut now: impl Iterator<Item = &'a Aabb>) -> bool {
        self.touched.iter().all(|before| now.next().is_some_and(|now| same_box(before, now))) && now.next().is_none()
    }
}

fn same_bits(first: &[f64; 3], second: &[f64; 3]) -> bool {
    first.map(f64::to_bits) == second.map(f64::to_bits)
}

pub type CollideMemo = Option<Box<Recall<CollideKey, [f64; 3]>>>;

pub fn remembered_collide(mover: &Mover, movement: [f64; 3], memo: &mut CollideMemo) -> [f64; 3] {
    let level = &mover.world.levels[mover.level];
    let edges = level.border.edges();
    level.recall_if(memo, |known| known.holds(mover, movement, edges), || CollideKey::of(mover, movement, edges), || collide(mover, movement))
}

fn entity_colliders(swept: Aabb, others: &[Aabb]) -> Vec<VoxelShape> {
    touched(&swept, others).map(|other| calcite_physics::create(other.min, other.max)).collect()
}

pub fn collides_with_anything_new(world: &World, level: usize, others: &[Aabb], (old_area, new_area): (&Aabb, &Aabb), context: &CollisionContext) -> bool {
    let margin = f64::from(NEW_COLLISION_MARGIN);
    let new_area = new_area.deflate(margin);
    let old_shape = BoxShape::new(old_area.deflate(margin));
    entity_colliders(new_area, others).iter().any(|shape| !old_shape.overlaps(shape))
        || BlockCollisions::new(LevelView { world, level }, context, new_area).any(|(_, shape)| !old_shape.overlaps(&shape))
}

pub fn no_entity_collision(area: &Aabb, others: &[Aabb]) -> bool {
    touched(area, others).all(|other| calcite_physics::create(other.min, other.max).is_empty())
}

fn touched<'a>(area: &Aabb, others: &'a [Aabb]) -> impl Iterator<Item = &'a Aabb> {
    let search = area.inflate([ENTITY_COLLISION_MARGIN; 3]);
    let sized = area.size() >= ENTITY_COLLISION_MARGIN;
    others.iter().filter(move |other| sized && other.intersects(&search))
}

pub fn block_collisions(world: &World, level: usize, area: Aabb, fluids: Fluids) -> BlockCollisions<'static, LevelView<'_>> {
    BlockCollisions::new(LevelView { world, level }, fluids.context(), area)
}

pub fn no_collision(world: &World, level: usize, area: Aabb, fluids: Fluids) -> bool {
    calcite_physics::no_block_collision(LevelView { world, level }, fluids.context(), area)
}

pub fn no_collision_for(world: &World, level: usize, area: Aabb, context: &CollisionContext) -> bool {
    calcite_physics::no_block_collision(LevelView { world, level }, context, area)
}

pub fn no_collision_at(world: &World, level: usize, (area, position): (Aabb, [f64; 3]), context: &CollisionContext, colliders: &[Aabb]) -> bool {
    no_collision_for(world, level, area, context) && no_entity_collision(&area, colliders) && !hits_border(&world.levels[level].border, position, &area)
}

pub fn no_collision_without(world: &World, level: usize, area: Aabb, fluids: Fluids, gone: [i32; 3]) -> bool {
    calcite_physics::no_block_collision(Without { inner: LevelView { world, level }, gone }, fluids.context(), area)
}

#[derive(Clone, Copy)]
struct Without<G> {
    inner: G,
    gone: [i32; 3],
}

impl<G: BlockGetter> BlockGetter for Without<G> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        if pos == self.gone { BlockState::AIR } else { self.inner.block_state(pos) }
    }

    fn block_entity_shape(&self, pos: [i32; 3]) -> Option<BlockEntityShape> {
        if pos == self.gone { None } else { self.inner.block_entity_shape(pos) }
    }

    fn section_shapes(&self, y: i32) -> SectionShapes {
        self.inner.section_shapes(y)
    }
}

impl<G: CollisionGetter> CollisionGetter for Without<G> {
    type Chunk = Without<G::Chunk>;

    fn chunk_for_collisions(&self, chunk_x: i32, chunk_z: i32) -> Option<Without<G::Chunk>> {
        self.inner.chunk_for_collisions(chunk_x, chunk_z).map(|inner| Without { inner, gone: self.gone })
    }
}

pub fn no_collision_in(level: &Level, area: Aabb, fluids: Fluids) -> bool {
    no_collision_in_for(level, area, fluids.context())
}

pub fn no_collision_in_for(level: &Level, area: Aabb, context: &CollisionContext) -> bool {
    calcite_physics::no_block_collision(LoadedLevel(level), context, area)
}

const CLIMBABLE: &str = "minecraft:climbable";
const OPEN: &str = "open";

pub fn block_floor_height(world: &World, level: usize, [x, y, z]: [i32; 3]) -> f64 {
    let view = LevelView { world, level };
    let shape = |pos: [i32; 3]| calcite_physics::collision_shape(world.block_state(level, pos), &view, pos, &WITHOUT_FLUIDS);
    let own = shape([x, y, z]);
    if !own.is_empty() {
        return own.max(1);
    }
    let below = shape([x, y - 1, z]).max(1);
    if below >= 1.0 { below - 1.0 } else { f64::NEG_INFINITY }
}

pub fn standing_floor_height(world: &World, level: usize, [x, y, z]: [i32; 3]) -> f64 {
    let own = standing_shape(world, level, [x, y, z]);
    if let Some(own) = own.filter(|shape| !shape.is_empty()) {
        return own.max(1);
    }
    let below = standing_shape(world, level, [x, y - 1, z]).map_or(f64::NEG_INFINITY, |shape| shape.max(1));
    if below >= 1.0 { below - 1.0 } else { f64::NEG_INFINITY }
}

fn standing_shape(world: &World, level: usize, pos: [i32; 3]) -> Option<calcite_physics::VoxelShape> {
    let state = world.block_state(level, pos);
    let open_trapdoor = state.block().redstone_rule() == calcite_data::RedstoneRule::TrapDoor && crate::world::interaction::is_true(state, OPEN);
    if crate::world::interaction::has_tag(state, CLIMBABLE) || open_trapdoor {
        return None;
    }
    Some(calcite_physics::collision_shape(state, &LevelView { world, level }, pos, &WITHOUT_FLUIDS))
}

pub fn ceiling_from(world: &World, level: usize, [x, y, z]: [i32; 3], blocks: i32) -> f64 {
    let view = LevelView { world, level };
    for step in 0..blocks {
        let pos = [x, y + step, z];
        let shape = calcite_physics::collision_shape(world.block_state(level, pos), &view, pos, &WITHOUT_FLUIDS);
        if !shape.is_empty() {
            return f64::from(y + step) + shape.min(1);
        }
    }
    f64::INFINITY
}

pub fn find_supporting_block(world: &World, level: usize, context: &CollisionContext, area: Aabb, position: [f64; 3]) -> Option<[i32; 3]> {
    calcite_physics::find_supporting_block(LevelView { world, level }, context, area, position)
}

pub fn only_air(world: &World, level: usize, area: &Aabb) -> bool {
    let level = &world.levels[level];
    let low = area.min.map(|value| value.floor() as i32);
    let high = area.max.map(|value| value.floor() as i32);
    let (bottom, top) = (low[1].max(level.min_y()), high[1].min(level.max_y()));
    for chunk_x in low[0] >> 4..=high[0] >> 4 {
        for chunk_z in low[2] >> 4..=high[2] >> 4 {
            let Some(chunk) = level.chunk_for_reading(chunk_x, chunk_z) else {
                continue;
            };
            let columns = |chunk_low: i32, axis: usize| (low[axis].max(chunk_low << 4), high[axis].min((chunk_low << 4) + 15));
            let ((x0, x1), (z0, z1)) = (columns(chunk_x, 0), columns(chunk_z, 2));
            for y in bottom..=top {
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        if !chunk.block((x & 15) as usize, y, (z & 15) as usize).is_air() {
                            return false;
                        }
                    }
                }
            }
        }
    }
    true
}

pub fn contains_any_liquid(world: &World, level: usize, area: &Aabb) -> bool {
    contains_any_liquid_in(&world.levels[level], area)
}

pub fn contains_any_liquid_in(level: &Level, area: &Aabb) -> bool {
    !every_block(|x, z| level.loaded_chunk(x, z), area, |state| state.fluid_state().is_empty())
}

pub fn contains_any_liquid_in_chunk(chunk: &Chunk, pos: (i32, i32), area: &Aabb) -> bool {
    !every_block(|x, z| ((x, z) == pos).then_some(chunk), area, |state| state.fluid_state().is_empty())
}

pub fn no_collision_in_chunk(chunk: &Chunk, pos: (i32, i32), area: Aabb) -> bool {
    calcite_physics::no_block_collision(OneChunk { chunk, pos }, Fluids::Pass.context(), area)
}

pub fn can_stand_on_in_chunk(chunk: &Chunk, pos: (i32, i32), block: [i32; 3], context: &CollisionContext) -> bool {
    let getter = OneChunk { chunk, pos };
    calcite_physics::entity_can_stand_on(getter.block_state(block), &getter, block, context)
}

#[derive(Clone, Copy)]
struct OneChunk<'a> {
    chunk: &'a Chunk,
    pos: (i32, i32),
}

impl BlockGetter for OneChunk<'_> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        if (pos[0] >> 4, pos[2] >> 4) == self.pos { ChunkView(self.chunk).block_state(pos) } else { BlockState::AIR }
    }
}

impl<'a> CollisionGetter for OneChunk<'a> {
    type Chunk = ChunkView<'a>;

    fn chunk_for_collisions(&self, chunk_x: i32, chunk_z: i32) -> Option<ChunkView<'a>> {
        ((chunk_x, chunk_z) == self.pos).then_some(ChunkView(self.chunk))
    }
}

fn every_block<'c>(chunk_at: impl Fn(i32, i32) -> Option<&'c Chunk>, area: &Aabb, test: impl Fn(BlockState) -> bool) -> bool {
    let low = area.min.map(|value| value.floor() as i32);
    let high = area.max.map(|value| value.floor() as i32);
    for x in low[0]..=high[0] {
        for z in low[2]..=high[2] {
            let Some(chunk) = chunk_at(x >> 4, z >> 4) else {
                continue;
            };
            for y in low[1]..=high[1] {
                if !test(chunk.block((x & 15) as usize, y, (z & 15) as usize)) {
                    return false;
                }
            }
        }
    }
    true
}
