use calcite_data::BlockState;
use calcite_physics::SupportType;
use calcite_random::RandomSource;

use crate::feature::defs::{PredicateDef, RuleTestDef};
use crate::feature::level::LevelReader;
use crate::feature::survive::can_survive;
use crate::feature::traits::{can_be_replaced, is_solid};

fn offset([x, y, z]: [i32; 3], [dx, dy, dz]: [i32; 3]) -> [i32; 3] {
    [x + dx, y + dy, z + dz]
}

impl PredicateDef {
    pub fn test<L: LevelReader + ?Sized>(&self, region: &L, position: [i32; 3]) -> bool {
        match self {
            PredicateDef::True => true,
            PredicateDef::Not(inner) => !inner.test(region, position),
            PredicateDef::AllOf(parts) => parts.iter().all(|part| part.test(region, position)),
            PredicateDef::AnyOf(parts) => parts.iter().any(|part| part.test(region, position)),
            PredicateDef::MatchingBlocks { offset: at, blocks } => blocks.contains(region.block(offset(position, *at))),
            PredicateDef::MatchingBlockTag { offset: at, tag } => tag.contains(region.block(offset(position, *at))),
            PredicateDef::MatchingFluids { offset: at, fluids, state } => {
                let tested = offset(position, *at);
                fluids.members().contains(&region.fluid(tested).kind) && state.matches(region.block(tested).fluid_state())
            }
            PredicateDef::Solid { offset: at } => is_solid(region.block(offset(position, *at))),
            PredicateDef::Replaceable { offset: at } => can_be_replaced(region.block(offset(position, *at))),
            PredicateDef::InsideWorldBounds { offset: at } => !region.is_outside_build_height(offset(position, *at)[1]),
            PredicateDef::Unobstructed { .. } => region.unobstructed(position),
            PredicateDef::WouldSurvive { offset: at, state } => can_survive(state.get(), region, offset(position, *at)),
            PredicateDef::HasSturdyFace { offset: at, direction } => {
                let tested = offset(position, *at);
                region.face_sturdy(region.block(tested), tested, *direction, SupportType::Full)
            }
            PredicateDef::HeightRange { min, max } => {
                let generation = region.generation();
                (generation.resolve(*min)..=generation.resolve(*max)).contains(&position[1])
            }
            PredicateDef::MatchingBiomes(biomes) => biomes.members().contains(&region.biome(position)),
            PredicateDef::VolumeMatch { min, max, predicate } => {
                for x in min[0]..=max[0] {
                    for z in min[2]..=max[2] {
                        for y in min[1]..=max[1] {
                            if !predicate.test(region, offset(position, [x, y, z])) {
                                return false;
                            }
                        }
                    }
                }
                true
            }
            PredicateDef::BelowHeightmap(kind) => position[1] < region.height(*kind, position[0], position[2]),
        }
    }
}

impl RuleTestDef {
    #[inline]
    pub fn is_pure_state(&self) -> bool {
        match self {
            RuleTestDef::AlwaysTrue | RuleTestDef::Tag(_) | RuleTestDef::Block(_) | RuleTestDef::State(_) => true,
            RuleTestDef::RandomBlock(..) | RuleTestDef::RandomState(..) | RuleTestDef::Height { .. } => false,
            RuleTestDef::Not(inner) => inner.is_pure_state(),
            RuleTestDef::AllOf(parts) | RuleTestDef::AnyOf(parts) => parts.iter().all(RuleTestDef::is_pure_state),
        }
    }

    #[inline]
    pub fn may_match_air(&self) -> bool {
        match self {
            RuleTestDef::AlwaysTrue | RuleTestDef::Height { .. } | RuleTestDef::Not(_) => true,
            RuleTestDef::Tag(tag) => tag.contains(BlockState::AIR),
            RuleTestDef::Block(block) => block.get() == BlockState::AIR.block(),
            RuleTestDef::State(expected) => expected.get() == BlockState::AIR,
            RuleTestDef::RandomBlock(block, _) => block.get() == BlockState::AIR.block(),
            RuleTestDef::RandomState(expected, _) => expected.get() == BlockState::AIR,
            RuleTestDef::AllOf(parts) => parts.iter().all(RuleTestDef::may_match_air),
            RuleTestDef::AnyOf(parts) => parts.iter().any(RuleTestDef::may_match_air),
        }
    }

    pub fn draws_on_air(&self) -> bool {
        match self {
            RuleTestDef::RandomBlock(block, _) => block.get() == BlockState::AIR.block(),
            RuleTestDef::RandomState(expected, _) => expected.get() == BlockState::AIR,
            RuleTestDef::Not(inner) => inner.draws_on_air(),
            RuleTestDef::AllOf(parts) | RuleTestDef::AnyOf(parts) => parts.iter().any(RuleTestDef::draws_on_air),
            RuleTestDef::AlwaysTrue | RuleTestDef::Height { .. } | RuleTestDef::Tag(_) | RuleTestDef::Block(_) | RuleTestDef::State(_) => false,
        }
    }

    #[inline]
    pub fn test(&self, state: BlockState, position: [i32; 3], random: &mut impl RandomSource) -> bool {
        match self {
            RuleTestDef::AlwaysTrue => true,
            RuleTestDef::Tag(tag) => tag.contains(state),
            RuleTestDef::Block(block) => state.block() == block.get(),
            RuleTestDef::State(expected) => state == expected.get(),
            RuleTestDef::RandomBlock(block, probability) => state.block() == block.get() && random.next_float() < *probability,
            RuleTestDef::RandomState(expected, probability) => state == expected.get() && random.next_float() < *probability,
            RuleTestDef::Height { min, max } => (*min..=*max).contains(&position[1]),
            RuleTestDef::Not(inner) => !inner.test(state, position, random),
            RuleTestDef::AllOf(parts) => parts.iter().all(|part| part.test(state, position, random)),
            RuleTestDef::AnyOf(parts) => parts.iter().any(|part| part.test(state, position, random)),
        }
    }
}
