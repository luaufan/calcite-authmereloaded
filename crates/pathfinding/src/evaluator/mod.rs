mod amphibious;
mod fly;
mod mob_classes;
mod mob_types;
mod swim;
mod walk;

use std::cell::RefCell;

use calcite_data::BlockState;

use crate::blocks::BlockPathTypes;
use crate::cache::PathTypeCache;
use crate::collision::{PathView, has_block_collision};
use crate::java::floor_f32;
use crate::mob::{MobView, PathfinderMob};
use crate::node::{Node, Nodes};
use crate::path_type::PathType;
use crate::pos::{as_long, floor};
use crate::table::FlatTable;
use crate::tuning::tuning;
use crate::world::{Aabb, PathWorld};

const SPARE_TABLES: usize = 2;

#[derive(Default)]
struct Tables {
    nodes: Nodes,
    mob_types: FlatTable<i64, PathType>,
    collisions: FlatTable<[u64; 6], bool>,
}

thread_local! {
    static SPARE: RefCell<Vec<Tables>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluatorKind {
    Walk,
    Swim { allow_breaching: bool },
    Fly,
    Amphibious { prefers_shallow_swimming: bool },
    Frog,
    CreakingHome,
}

pub struct NodeEvaluator {
    kind: EvaluatorKind,
    can_pass_doors: bool,
    can_open_doors: bool,
    can_float: bool,
    can_walk_over_fences: bool,
    pub(crate) nodes: Nodes,
    mob_types: FlatTable<i64, PathType>,
    collisions: FlatTable<[u64; 6], bool>,
    saved_walkable: f32,
    saved_water_border: f32,
}

impl NodeEvaluator {
    pub fn new(kind: EvaluatorKind) -> NodeEvaluator {
        NodeEvaluator {
            kind,
            can_pass_doors: true,
            can_open_doors: false,
            can_float: false,
            can_walk_over_fences: false,
            nodes: Nodes::default(),
            mob_types: FlatTable::default(),
            collisions: FlatTable::default(),
            saved_walkable: 0.0,
            saved_water_border: 0.0,
        }
    }

    pub fn kind(&self) -> EvaluatorKind {
        self.kind
    }

    pub fn set_can_pass_doors(&mut self, value: bool) {
        self.can_pass_doors = value;
    }

    pub fn set_can_open_doors(&mut self, value: bool) {
        self.can_open_doors = value;
    }

    pub fn set_can_float(&mut self, value: bool) {
        self.can_float = value;
    }

    pub fn set_can_walk_over_fences(&mut self, value: bool) {
        self.can_walk_over_fences = value;
    }

    pub fn can_pass_doors(&self) -> bool {
        self.can_pass_doors
    }

    pub fn can_open_doors(&self) -> bool {
        self.can_open_doors
    }

    pub fn can_float(&self) -> bool {
        self.can_float
    }

    pub fn can_walk_over_fences(&self) -> bool {
        self.can_walk_over_fences
    }

    pub(crate) fn prepare(&mut self, mob: &mut impl PathfinderMob) {
        let tables = SPARE.with(|spare| spare.borrow_mut().pop()).unwrap_or_default();
        self.nodes = tables.nodes;
        self.mob_types = tables.mob_types;
        self.collisions = tables.collisions;
        match self.kind {
            EvaluatorKind::Walk | EvaluatorKind::CreakingHome => mob.on_pathfinding_start(),
            EvaluatorKind::Fly => {
                mob.on_pathfinding_start();
                mob.on_pathfinding_start();
            }
            EvaluatorKind::Amphibious { .. } | EvaluatorKind::Frog => {
                let amphibious = &tuning().amphibious;
                mob.on_pathfinding_start();
                mob.set_pathfinding_malus(PathType::Water, amphibious.water_malus);
                self.saved_walkable = mob.pathfinding_malus(PathType::Walkable);
                mob.set_pathfinding_malus(PathType::Walkable, amphibious.walkable_malus);
                self.saved_water_border = mob.pathfinding_malus(PathType::WaterBorder);
                mob.set_pathfinding_malus(PathType::WaterBorder, amphibious.water_border_malus);
            }
            EvaluatorKind::Swim { .. } => {}
        }
    }

    pub(crate) fn done(&mut self, mob: &mut impl PathfinderMob) {
        match self.kind {
            EvaluatorKind::Walk | EvaluatorKind::CreakingHome => mob.on_pathfinding_done(),
            EvaluatorKind::Fly => {
                mob.on_pathfinding_done();
                mob.on_pathfinding_done();
            }
            EvaluatorKind::Amphibious { .. } | EvaluatorKind::Frog => {
                mob.set_pathfinding_malus(PathType::Walkable, self.saved_walkable);
                mob.set_pathfinding_malus(PathType::WaterBorder, self.saved_water_border);
                mob.on_pathfinding_done();
            }
            EvaluatorKind::Swim { .. } => {}
        }
        let mut tables = Tables {
            nodes: std::mem::take(&mut self.nodes),
            mob_types: std::mem::take(&mut self.mob_types),
            collisions: std::mem::take(&mut self.collisions),
        };
        tables.nodes.clear();
        tables.mob_types.clear();
        tables.collisions.clear();
        SPARE.with(|spare| {
            let mut spare = spare.borrow_mut();
            if spare.len() < SPARE_TABLES {
                spare.push(tables);
            }
        });
    }

    pub fn path_type_of_mob<W: PathWorld>(
        &mut self,
        world: &W,
        cache: Option<&mut PathTypeCache>,
        mob: &mut impl PathfinderMob,
        [x, y, z]: [i32; 3],
    ) -> PathType {
        self.prepare(mob);
        let blocks = BlockPathTypes::current();
        let view = MobView::read(mob);
        let path_type = Search::new(self, world, &blocks, cache, view).mob_type(x, y, z);
        self.done(mob);
        path_type
    }

    pub fn path_type<W: PathWorld>(
        &mut self,
        world: &W,
        cache: Option<&mut PathTypeCache>,
        mob: &mut impl PathfinderMob,
        [x, y, z]: [i32; 3],
    ) -> PathType {
        self.prepare(mob);
        let blocks = BlockPathTypes::current();
        let view = MobView::read(mob);
        let path_type = Search::new(self, world, &blocks, cache, view).position_type(x, y, z);
        self.done(mob);
        path_type
    }
}

impl NodeEvaluator {
    pub fn static_path_type<W: PathWorld>(
        world: &W,
        cache: Option<&mut PathTypeCache>,
        mob: &impl PathfinderMob,
        [x, y, z]: [i32; 3],
    ) -> PathType {
        let mut walker = NodeEvaluator::new(EvaluatorKind::Walk);
        let blocks = BlockPathTypes::current();
        let view = MobView::read(mob);
        Search::new(&mut walker, world, &blocks, cache, view).static_type(x, y, z)
    }

    pub fn neighbors_of<W: PathWorld>(
        &mut self,
        world: &W,
        cache: Option<&mut PathTypeCache>,
        mob: &mut impl PathfinderMob,
        [x, y, z]: [i32; 3],
    ) -> Vec<Node> {
        self.prepare(mob);
        let blocks = BlockPathTypes::current();
        let view = MobView::read(mob);
        let mut search = Search::new(self, world, &blocks, cache, view);
        let id = search.get_node(x, y, z);
        let mut out = [0; 32];
        let count = search.neighbors(&mut out, id);
        let found = out[..count].iter().map(|&neighbor| search.eval.nodes[neighbor]).collect();
        self.done(mob);
        found
    }
}

pub(crate) struct Search<'a, W: PathWorld> {
    pub eval: &'a mut NodeEvaluator,
    world: &'a W,
    blocks: &'a BlockPathTypes,
    cache: Option<&'a mut PathTypeCache>,
    pub mob: MobView,
    entity_width: i32,
    entity_height: i32,
    entity_depth: i32,
    min_y: i32,
}

impl<'a, W: PathWorld> Search<'a, W> {
    pub fn new(
        eval: &'a mut NodeEvaluator,
        world: &'a W,
        blocks: &'a BlockPathTypes,
        cache: Option<&'a mut PathTypeCache>,
        mob: MobView,
    ) -> Search<'a, W> {
        let entity_width = floor_f32(mob.body.width + 1.0);
        let entity_height = floor_f32(mob.body.height + 1.0);
        Search {
            eval,
            world,
            blocks,
            cache,
            mob,
            entity_width,
            entity_height,
            entity_depth: entity_width,
            min_y: world.min_y(),
        }
    }

    pub fn nodes(&mut self) -> &mut Nodes {
        &mut self.eval.nodes
    }

    pub fn start(&mut self, random: &mut impl FnMut(i32) -> i32) -> u32 {
        match self.eval.kind {
            EvaluatorKind::Walk | EvaluatorKind::CreakingHome => self.walk_start(),
            EvaluatorKind::Swim { .. } => self.swim_start(),
            EvaluatorKind::Fly => self.fly_start(random),
            EvaluatorKind::Amphibious { .. } => self.amphibious_start(),
            EvaluatorKind::Frog => self.frog_start(),
        }
    }

    pub fn target(&mut self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        let y = if self.is_amphibious() { floor(f64::from(y) + 0.5) } else { y };
        self.eval.nodes.get_or_create(x, y, z);
        [x, y, z]
    }

    pub fn neighbors(&mut self, out: &mut [u32; 32], current: u32) -> usize {
        match self.eval.kind {
            EvaluatorKind::Walk | EvaluatorKind::CreakingHome => self.walk_neighbors(out, current),
            EvaluatorKind::Swim { .. } => self.swim_neighbors(out, current),
            EvaluatorKind::Fly => self.fly_neighbors(out, current),
            EvaluatorKind::Amphibious { .. } | EvaluatorKind::Frog => self.amphibious_neighbors(out, current),
        }
    }

    fn is_amphibious(&self) -> bool {
        matches!(self.eval.kind, EvaluatorKind::Amphibious { .. } | EvaluatorKind::Frog)
    }

    fn node(&self, id: u32) -> &Node {
        &self.eval.nodes[id]
    }

    fn node_mut(&mut self, id: u32) -> &mut Node {
        &mut self.eval.nodes[id]
    }

    fn get_node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        self.eval.nodes.get_or_create(x, y, z)
    }

    fn block(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.world.block_state(x, y, z)
    }

    fn state_type(&mut self, x: i32, y: i32, z: i32) -> PathType {
        let world = self.world;
        let blocks = self.blocks;
        let compute = || blocks.path_type(world.block_state(x, y, z));
        match self.cache.as_deref_mut() {
            Some(cache) => cache.get_or_compute(x, y, z, compute),
            None => compute(),
        }
    }

    fn cached_type(&mut self, x: i32, y: i32, z: i32) -> PathType {
        let key = as_long(x, y, z);
        if let Some(path_type) = self.eval.mob_types.get(key) {
            return path_type;
        }
        let path_type = self.mob_type(x, y, z);
        self.eval.mob_types.insert(key, path_type);
        path_type
    }

    fn malus(&self, path_type: PathType) -> f32 {
        self.mob.malus(path_type)
    }

    fn static_floor_level(&self, x: i32, y: i32, z: i32) -> f64 {
        let below = y - 1;
        f64::from(below) + self.blocks.collision_top(self.block(x, below, z), &PathView(self.world), [x, below, z]).unwrap_or(0.0)
    }

    fn floor_level(&self, x: i32, y: i32, z: i32) -> f64 {
        if (self.eval.can_float || self.is_amphibious()) && self.blocks.has_floatable_fluid(self.block(x, y, z)) {
            f64::from(y) + 0.5
        } else {
            self.static_floor_level(x, y, z)
        }
    }

    fn has_collisions(&mut self, area: &Aabb) -> bool {
        let key = [area.min[0], area.min[1], area.min[2], area.max[0], area.max[1], area.max[2]].map(f64::to_bits);
        if let Some(collides) = self.eval.collisions.get(key) {
            return collides;
        }
        let collides = has_block_collision(self.world, &self.mob.collision, area) || self.world.border_blocks(self.mob.body.position, area);
        self.eval.collisions.insert(key, collides);
        collides
    }

    fn stands_on_fluid(&self, state: BlockState) -> bool {
        self.mob.body.stands_on_lava && self.blocks.has_lava(state)
    }

    fn start_node(&mut self, [x, y, z]: [i32; 3]) -> u32 {
        let id = self.get_node(x, y, z);
        let [x, y, z] = self.node(id).position();
        let path_type = self.cached_type(x, y, z);
        let malus = self.malus(path_type);
        let node = self.node_mut(id);
        node.path_type = path_type;
        node.cost_malus = malus;
        id
    }
}
