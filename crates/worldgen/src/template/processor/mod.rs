mod aging;
mod defs;
pub mod rules;

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};
use calcite_nbt::Compound;
use calcite_random::{LegacyRandom, PositionalRandomFactory, RandomSource, position_seed};
use crate::HeightmapKind;
use crate::feature::LevelReader;
use crate::feature::defs::{BlockSet, IntDef, RuleTestDef};

use crate::template::classes::is_full_shape;
use crate::template::geometry::shuffle;
use crate::template::final_state::parse_for_block;
use crate::template::Template;
use rules::{Modifier, Rule};

pub use defs::processor_list;

pub fn ignore_structure_blocks() -> &'static Processor {
    static IGNORE: LazyLock<Processor> = LazyLock::new(|| Processor::Ignore(vec![crate::block!("minecraft:structure_block")]));
    &IGNORE
}

pub fn ignore_structure_blocks_and_air() -> &'static Processor {
    static IGNORE: LazyLock<Processor> =
        LazyLock::new(|| Processor::Ignore(vec![crate::block!("minecraft:air"), crate::block!("minecraft:structure_block")]));
    &IGNORE
}

pub enum Processor {
    Rule(Vec<Rule>),
    BlockRot { rottable: Option<BlockSet>, integrity: f32 },
    Protected(BlockSet),
    Capped { delegate: Box<Processor>, limit: IntDef },
    Nop,
    Ignore(Vec<Block>),
    Gravity { heightmap: HeightmapKind, offset: i32 },
    JigsawReplacement,
    BlockAge { mossiness: f32 },
    Blackstone,
    LavaSubmerged,
}

#[derive(Clone)]
pub enum TagRef {
    None,
    Template(u16),
    Owned(Box<Compound>),
}

#[derive(Clone)]
pub struct Processed {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub tag: TagRef,
}

pub struct Context<'c, L, R> {
    pub level: &'c mut L,
    pub template: &'c Template,
    pub position: [i32; 3],
    pub reference: [i32; 3],
    pub random: Option<&'c mut R>,
}

fn positional([x, y, z]: [i32; 3]) -> LegacyRandom {
    LegacyRandom::new(position_seed(x, y, z))
}

impl<L: LevelReader, R: RandomSource> Context<'_, L, R> {
    fn next_float(&mut self, pos: [i32; 3]) -> f32 {
        match self.random.as_deref_mut() {
            Some(random) => random.next_float(),
            None => positional(pos).next_float(),
        }
    }
}

impl TagRef {
    pub fn get<'t>(&'t self, template: &'t Template) -> Option<&'t Compound> {
        match self {
            TagRef::None => None,
            TagRef::Template(index) => Some(template.tag(*index)),
            TagRef::Owned(tag) => Some(tag),
        }
    }

    pub fn into_owned(self, template: &Template) -> Option<Compound> {
        match self {
            TagRef::None => None,
            TagRef::Template(index) => Some(template.tag(index).copy()),
            TagRef::Owned(tag) => Some(*tag),
        }
    }
}

impl Processed {
    fn same(&self, other: &Processed, template: &Template) -> bool {
        self.pos == other.pos && self.state == other.state && self.tag.get(template) == other.tag.get(template)
    }
}

impl Processor {
    pub fn evaluates_entire_piece(&self) -> bool {
        matches!(self, Processor::Capped { .. })
    }

    pub fn process<L: LevelReader, R: RandomSource>(&self, context: &mut Context<L, R>, relative: [i32; 3], info: Processed) -> Option<Processed> {
        match self {
            Processor::Rule(rules) => Some(apply_rules(rules, context, info)),
            Processor::BlockRot { rottable, integrity } => {
                let rots = rottable.as_ref().is_none_or(|set| set.contains(info.state));
                (!rots || context.next_float(info.pos) <= *integrity).then_some(info)
            }
            Processor::Protected(set) => (!set.contains(context.level.loading_block(info.pos))).then_some(info),
            Processor::Capped { .. } | Processor::Nop => Some(info),
            Processor::Ignore(blocks) => (!blocks.contains(&info.state.block())).then_some(info),
            Processor::Gravity { heightmap, offset } => {
                let [x, _, z] = info.pos;
                let kind = if context.level.is_server_level() { heightmap.finished() } else { *heightmap };
                let height = context.level.loading_height(kind, x, z) + offset;
                Some(Processed { pos: [x, height + relative[1], z], ..info })
            }
            Processor::JigsawReplacement => replace_jigsaw(context.template, info),
            Processor::BlockAge { mossiness } => {
                let aged = match context.random.as_deref_mut() {
                    Some(random) => aging::age(info.state, *mossiness, random),
                    None => aging::age(info.state, *mossiness, &mut positional(info.pos)),
                };
                Some(replaced(aged, info))
            }
            Processor::Blackstone => Some(replaced(aging::blackstone(info.state), info)),
            Processor::LavaSubmerged => {
                let lava = crate::state!("minecraft:lava");
                let submerged = context.level.loading_block(info.pos).block() == lava.block() && !is_full_shape(info.state);
                Some(replaced(submerged.then_some(lava), info))
            }
        }
    }

    pub fn finalize<L: LevelReader, R: RandomSource>(&self, context: &mut Context<L, R>, originals: &[[i32; 3]], processed: &mut [Processed]) {
        let Processor::Capped { delegate, limit } = self else {
            return;
        };
        if limit.max_inclusive() == 0 || processed.is_empty() {
            return;
        }
        let [x, y, z] = context.position;
        let mut random = LegacyRandom::new(context.level.seed()).fork_positional().at(x, y, z);
        let most = limit.sample(&mut random).min(processed.len() as i32);
        if most < 1 {
            return;
        }
        let most = most as usize;
        let mut indices: Vec<usize> = (0..processed.len()).collect();
        shuffle(&mut indices, &mut random);
        let mut replaced = 0;
        for index in indices {
            if replaced >= most {
                break;
            }
            let current = &processed[index];
            if let Some(altered) = delegate.process(context, originals[index], current.clone())
                && !altered.same(current, context.template)
            {
                replaced += 1;
                processed[index] = altered;
            }
        }
    }
}

fn replaced(state: Option<BlockState>, info: Processed) -> Processed {
    match state {
        Some(state) => Processed { state, ..info },
        None => info,
    }
}

fn location_matches<L: LevelReader>(location: &RuleTestDef, level: &mut L, pos: [i32; 3], random: &mut LegacyRandom) -> bool {
    let world = if matches!(location, RuleTestDef::AlwaysTrue) { BlockState::AIR } else { level.loading_block(pos) };
    location.test(world, pos, random)
}

fn apply_rules<L: LevelReader, R>(rules: &[Rule], context: &mut Context<L, R>, info: Processed) -> Processed {
    let mut random = positional(info.pos);
    for rule in rules {
        if rule.input.test(info.state, info.pos, &mut random)
            && location_matches(&rule.location, context.level, info.pos, &mut random)
            && rule.position.test(info.pos, context.reference, &mut random)
        {
            let tag = match rule.modifier {
                Modifier::Passthrough => info.tag,
                ref modifier => modifier.apply(info.tag.into_owned(context.template), &mut random).map_or(TagRef::None, |tag| TagRef::Owned(Box::new(tag))),
            };
            return Processed { pos: info.pos, state: rule.output, tag };
        }
    }
    info
}

fn replace_jigsaw(template: &Template, info: Processed) -> Option<Processed> {
    if info.state.block() != crate::block!("minecraft:jigsaw") {
        return Some(info);
    }
    let final_state = match &info.tag {
        TagRef::None => return Some(info),
        TagRef::Template(index) => template.final_state(*index)?,
        TagRef::Owned(tag) => parse_for_block(tag.string("final_state").unwrap_or("minecraft:air"))?,
    };
    (final_state.block() != crate::block!("minecraft:structure_void")).then_some(Processed { pos: info.pos, state: final_state, tag: TagRef::None })
}
