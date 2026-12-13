use std::collections::HashMap;

use crate::compile::{Compiler, Function};
use crate::context::SamplerContext;
use crate::definition::DefId;
use crate::providers::Generation;
use crate::sampler::Program;
use crate::seeding::Seeding;
use crate::tables::tables;

pub struct CornerSamplers {
    program: Program,
    functions: HashMap<DefId, Function>,
}

impl CornerSamplers {
    pub fn new(seed: i64, legacy_random_source: bool, anchors: Generation) -> CornerSamplers {
        let seeding = Seeding::new(seed, legacy_random_source);
        let mut compiler = Compiler::new(&seeding, anchors);
        let functions = tables().structures.corner_functions.iter().map(|&def| (def, compiler.compile(def))).collect();
        CornerSamplers { program: compiler.finish(), functions }
    }

    pub fn sample_uncached(&self, def: DefId, [x, y, z]: [i32; 3]) -> f32 {
        let function = self.functions.get(&def).expect("every corner constraint's density function is compiled");
        self.program.sample(&mut SamplerContext::uncached(), function.node, x, y, z)
    }
}
