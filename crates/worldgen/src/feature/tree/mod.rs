mod cherry;
mod decorators;
pub mod defs;
mod fallen;
mod fancy;
mod foliage;
mod leaves;
mod poplar;
mod roots;
mod shelf;
mod trunk;

use calcite_data::BlockState;

use crate::feature::blocks::{flag, known, try_with, valid_tree_pos};
use crate::feature::defs::{FeatureDef, SizeDef, TreeDef, feature_names, features};
use crate::feature::edges::{Bounds, update_shape_at_edge};
use crate::feature::java_set::PosSet;
use crate::feature::level::FeatureLevel;
use crate::feature::traits::FluidKind;
use decorators::Context;

pub use fallen::place as place_fallen;

pub fn named(name: &str) -> Option<&'static TreeDef> {
    let index = feature_names().iter().position(|feature| *feature == name)?;
    match features()[index] {
        FeatureDef::Tree(def) => Some(def),
        _ => None,
    }
}

pub(super) const KNOWN_SHAPE: u32 = 19;

#[derive(Default)]
struct Sets {
    roots: PosSet,
    trunks: PosSet,
    foliage: PosSet,
    decorations: PosSet,
}

struct Grower<'g, L: FeatureLevel> {
    level: &'g mut L,
    random: &'g mut L::Random,
    def: &'static TreeDef,
    sets: Sets,
}

pub fn place<L: FeatureLevel>(def: &'static TreeDef, level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let mut tree = Grower { level, random, def, sets: Sets::default() };
    if !tree.grow(origin) || tree.sets.trunks.is_empty() && tree.sets.foliage.is_empty() {
        return false;
    }
    let Grower { level, random, sets, .. } = tree;
    let Sets { roots, trunks, foliage, mut decorations } = sets;
    if !def.decorators.is_empty() {
        let mut context = Context::new(level, random, &trunks, &foliage, &roots, Some(&mut decorations));
        for decorator in def.decorators {
            context.decorate(decorator);
        }
    }
    let mut bounds = Bounds::empty();
    for set in [&roots, &trunks, &foliage, &decorations] {
        set.iter().for_each(|position| bounds.include(position));
    }
    let mut shape = leaves::update_leaves(level, random, &bounds, &trunks, &decorations, &roots);
    for position in foliage.iter() {
        shape.fill(bounds.local(position));
    }
    update_shape_at_edge(level, random, 3, &shape, bounds.min());
    true
}

impl SizeDef {
    fn at(&self, tree_height: i32, y: i32) -> i32 {
        if y < self.limit {
            return self.lower;
        }
        match self.upper_limit {
            None => self.upper,
            Some(upper_limit) if y >= tree_height - upper_limit => self.upper,
            Some(_) => self.middle,
        }
    }
}

impl<L: FeatureLevel> Grower<'_, L> {
    fn grow(&mut self, origin: [i32; 3]) -> bool {
        let def = self.def;
        let tree_height = def.trunk.tree_height(self.random);
        let foliage_height = def.foliage.height(self.random, tree_height);
        let leaf_radius = def.foliage.radius_for(self.random, tree_height - foliage_height);
        let trunk_origin = match &def.roots {
            Some(roots) => [origin[0], origin[1] + roots.trunk_offset_y.sample(self.random), origin[2]],
            None => origin,
        };
        let min_y = origin[1].min(trunk_origin[1]);
        let max_y = origin[1].max(trunk_origin[1]) + tree_height + 1;
        if min_y < self.level.min_y() + 1 || max_y > self.level.max_y() + 1 {
            return false;
        }
        let clipped = self.max_free_height(tree_height, trunk_origin);
        if clipped < tree_height && def.size.min_clipped_height.is_none_or(|min| clipped < min) {
            return false;
        }
        if let Some(roots) = &def.roots
            && !roots::place(self, roots, origin, trunk_origin)
        {
            return false;
        }
        for attachment in trunk::place(self, clipped, trunk_origin) {
            foliage::create(self, attachment, foliage_height, leaf_radius);
        }
        true
    }

    fn max_free_height(&self, tree_height: i32, [x, y, z]: [i32; 3]) -> i32 {
        for dy in 0..=tree_height + 1 {
            let radius = self.def.size.at(tree_height, dy);
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let state = self.level.block([x + dx, y + dy, z + dz]);
                    if !self.def.trunk.is_free(state) || !self.def.ignore_vines && state.block() == known().vine {
                        return dy - 2;
                    }
                }
            }
        }
        tree_height
    }

    fn set_root(&mut self, position: [i32; 3], state: BlockState) {
        self.sets.roots.insert(position);
        self.level.set_block(self.random, position, state, KNOWN_SHAPE);
    }

    fn set_trunk(&mut self, position: [i32; 3], state: BlockState) {
        self.sets.trunks.insert(position);
        self.level.set_block(self.random, position, state, KNOWN_SHAPE);
    }

    fn set_foliage(&mut self, position: [i32; 3], state: BlockState) {
        self.sets.foliage.insert(position);
        self.level.set_block(self.random, position, state, KNOWN_SHAPE);
    }

    fn try_place_leaf(&mut self, position: [i32; 3]) -> bool {
        let here = self.level.block(position);
        if flag(here, "persistent") || !valid_tree_pos(here) {
            return false;
        }
        let state = self.def.foliage_provider.state(&mut *self.level, self.random, position);
        let source = self.level.fluid(position).is_source_of(FluidKind::Water);
        self.set_foliage(position, try_with(state, "waterlogged", if source { "true" } else { "false" }));
        true
    }
}
