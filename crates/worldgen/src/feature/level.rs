use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, RedstoneRule};
use calcite_java::ReportedException;
use calcite_nbt::Tag;
use calcite_physics::{BlockEntityShape, BlockGetter, SupportType, has_collision_face, is_collision_face_full, is_collision_shape_full_block, is_face_sturdy, is_redstone_conductor, is_suffocating};
use calcite_random::RandomSource;

use crate::biome::Biome;
use crate::block_entity::BlockEntity;
use crate::chunk::{ChunkEntity, HeightmapKind};
use crate::feature::defs::FeatureId;
use crate::feature::kinds;
use crate::feature::random::WorldgenRandom;
use crate::feature::region::Region;
use crate::feature::shape::{self, ShapeLevel};
use crate::feature::traits::{self, Fluid, FluidKind, fluid};
use crate::providers::Generation;

const FEATURE_PLACEMENT: &str = "Feature placement";
const LEVEL_ATTRIBUTES: &str = "net.minecraft.world.level.Level.environmentAttributes()";
static REDSTONE_BLOCK: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:redstone_block").expect("redstone_block exists"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosKind {
    Fixed,
    Mutable,
}

pub trait LevelReader {
    fn block(&self, position: [i32; 3]) -> BlockState;
    fn min_y(&self) -> i32;
    fn max_y(&self) -> i32;
    fn raw_brightness(&self, position: [i32; 3]) -> i32;
    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32;
    fn biome(&self, position: [i32; 3]) -> Biome;
    fn generation(&self) -> Generation;
    fn seed(&self) -> i64;
    fn gen_depth(&self) -> i32;
    fn block_light(&self, position: [i32; 3]) -> i32;
    fn log_error(&mut self, message: String);
    fn is_server_level(&self) -> bool;

    fn sea_level(&self) -> i32 {
        self.generation().sea_level
    }

    fn block_entity_shape(&self, _position: [i32; 3]) -> Option<BlockEntityShape> {
        None
    }

    fn face_sturdy(&self, state: BlockState, position: [i32; 3], direction: Direction, support: SupportType) -> bool {
        is_face_sturdy(state, &Blocks(self), position, direction, support)
    }

    fn collision_shape_full_block(&self, state: BlockState, position: [i32; 3]) -> bool {
        is_collision_shape_full_block(state, &Blocks(self), position)
    }

    fn redstone_conductor(&self, state: BlockState, position: [i32; 3]) -> bool {
        is_redstone_conductor(state, &Blocks(self), position)
    }

    fn suffocating(&self, state: BlockState, position: [i32; 3]) -> bool {
        is_suffocating(state, &Blocks(self), position)
    }

    fn collision_face_full(&self, state: BlockState, position: [i32; 3], direction: Direction) -> bool {
        if state.has_dynamic_shape() {
            is_collision_face_full(state, &Blocks(self), position, direction)
        } else {
            traits::collision_face_full(state, direction)
        }
    }

    fn collision_top(&self, state: BlockState, position: [i32; 3]) -> bool {
        if state.has_dynamic_shape() { has_collision_face(state, &Blocks(self), position, Direction::Up) } else { traits::has_collision_top(state) }
    }

    fn section_block(&self, position: [i32; 3]) -> BlockState {
        if self.is_outside_build_height(position[1]) {
            return BlockState::AIR;
        }
        self.block(position)
    }

    fn fluid(&self, position: [i32; 3]) -> Fluid {
        fluid(self.block(position))
    }

    fn loading_block(&mut self, position: [i32; 3]) -> BlockState {
        self.block(position)
    }

    fn loading_fluid(&mut self, position: [i32; 3]) -> Fluid {
        fluid(self.loading_block(position))
    }

    fn loading_height(&mut self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        self.height(kind, x, z)
    }

    fn any_height_at_least(&self, kind: HeightmapKind, [min_x, min_z]: [i32; 2], [max_x, max_z]: [i32; 2], min_y: i32) -> bool {
        if min_x <= max_x && min_z <= max_z && self.height(kind, (min_x + max_x) >> 1, (min_z + max_z) >> 1) >= min_y {
            return true;
        }
        for chunk_z in min_z >> 4..=max_z >> 4 {
            let z_from = min_z.max(chunk_z << 4);
            let z_to = max_z.min((chunk_z << 4) + 15);
            for chunk_x in min_x >> 4..=max_x >> 4 {
                let x_from = min_x.max(chunk_x << 4);
                let x_to = max_x.min((chunk_x << 4) + 15);
                for x in x_from..=x_to {
                    for z in z_from..=z_to {
                        if self.height(kind, x, z) >= min_y {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn is_empty_block(&self, position: [i32; 3]) -> bool {
        self.block(position).is_air()
    }

    fn is_outside_build_height(&self, y: i32) -> bool {
        y < self.min_y() || y > self.max_y()
    }

    fn unobstructed(&self, _position: [i32; 3]) -> bool {
        true
    }
}

pub(crate) struct Blocks<'l, L: ?Sized>(pub(crate) &'l L);

impl<L: LevelReader + ?Sized> BlockGetter for Blocks<'_, L> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        self.0.block(pos)
    }

    fn block_entity_shape(&self, pos: [i32; 3]) -> Option<BlockEntityShape> {
        self.0.block_entity_shape(pos)
    }
}

pub trait FeatureLevel: LevelReader {
    type Random: RandomSource;

    fn set_block(&mut self, random: &mut Self::Random, position: [i32; 3], state: BlockState, flags: u32) -> bool;

    fn update_shape(
        &mut self,
        random: &mut Self::Random,
        state: BlockState,
        position: [i32; 3],
        direction: Direction,
        neighbor: BlockState,
    ) -> BlockState;

    fn is_beehive(&mut self, position: [i32; 3]) -> bool;

    fn store_bee(&mut self, position: [i32; 3], ticks_in_hive: i32);

    fn schedule_tick(&mut self, position: [i32; 3], block: Block, delay: i32);

    fn next_level_boolean(&mut self, random: &mut Self::Random) -> bool;

    fn place_feature(&mut self, random: &mut Self::Random, feature: FeatureId, origin: [i32; 3]) -> bool;

    fn mark_for_post_processing(&mut self, position: [i32; 3], kind: PosKind);

    fn destroy_block(&mut self, random: &mut Self::Random, position: [i32; 3]);

    fn ensure_can_write(&self, position: [i32; 3]) -> bool;

    fn set_section_block(&mut self, position: [i32; 3], state: BlockState);

    fn schedule_fluid_tick(&mut self, position: [i32; 3], fluid: FluidKind, delay: i32);

    fn add_entity(&mut self, entity: ChunkEntity);

    fn set_loot_table(&mut self, position: [i32; 3], table: &'static str, seed: &mut dyn FnMut() -> i64);

    fn set_spawner_entity(&mut self, random: &mut Self::Random, position: [i32; 3], entity: fn(&mut Self::Random) -> &'static str) -> bool;

    fn set_gateway_exit(&mut self, position: [i32; 3], exit: [i32; 3], exact: bool);

    fn place_ore_column(
        &mut self,
        def: &crate::feature::defs::OreDef,
        random: &mut Self::Random,
        x: i32,
        z: i32,
        y_min: i32,
        y_max: i32,
        skip_air: bool,
        last_hit: &mut (BlockState, usize),
        last_miss: &mut Option<BlockState>,
    ) -> u32 {
        let mut placed = 0;
        let whole_column = self.ensure_can_write([x, y_min, z]) && (y_max == y_min || self.ensure_can_write([x, y_max, z]));
        for y in y_min..=y_max {
            let position = [x, y, z];
            if !whole_column && !self.ensure_can_write(position) {
                continue;
            }
            let state = self.section_block(position);
            if *last_miss == Some(state) {
                continue;
            }
            let matched = if last_hit.1 != usize::MAX && state == last_hit.0 {
                Some(last_hit.1)
            } else {
                let found = def.targets.iter().position(|target| target.target.test(state, position, random));
                match found {
                    Some(idx) => *last_hit = (state, idx),
                    None => *last_miss = Some(state),
                }
                found
            };
            if let Some(idx) = matched {
                let keep = def.discard_chance <= 0.0
                    || (def.discard_chance < 1.0 && random.next_float() >= def.discard_chance)
                    || !Direction::ALL.iter().any(|dir| self.section_block(dir.relative(position)).is_air());
                if keep {
                    self.set_section_block(position, def.targets[idx].state.get());
                    placed += 1;
                }
            }
        }
        let _ = skip_air;
        placed
    }

    fn safe_set_block(&mut self, random: &mut Self::Random, position: [i32; 3], state: BlockState, can_replace: impl Fn(BlockState) -> bool) {
        if can_replace(self.block(position)) {
            self.set_block(random, position, state, 2);
        }
    }

    fn mark_above_for_post_processing(&mut self, [x, y, z]: [i32; 3]) {
        for above in y + 1..=y + 2 {
            if self.block([x, above, z]).is_air() {
                return;
            }
            self.mark_for_post_processing([x, above, z], PosKind::Mutable);
        }
    }
}

impl LevelReader for Region<'_> {
    fn log_error(&mut self, message: String) {
        Region::log_error(self, message);
    }

    #[inline(always)]
    fn is_server_level(&self) -> bool {
        false
    }

    #[inline]
    fn block(&self, position: [i32; 3]) -> BlockState {
        Region::block(self, position)
    }

    #[inline]
    fn section_block(&self, position: [i32; 3]) -> BlockState {
        Region::section_block(self, position)
    }

    #[inline(always)]
    fn is_outside_build_height(&self, y: i32) -> bool {
        Region::is_outside_build_height(self, y)
    }

    #[inline(always)]
    fn min_y(&self) -> i32 {
        Region::min_y(self)
    }

    #[inline(always)]
    fn max_y(&self) -> i32 {
        Region::max_y(self)
    }

    #[inline]
    fn raw_brightness(&self, position: [i32; 3]) -> i32 {
        Region::raw_brightness(self, position)
    }

    #[inline]
    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        Region::height(self, kind, x, z)
    }

    #[inline]
    fn any_height_at_least(&self, kind: HeightmapKind, min: [i32; 2], max: [i32; 2], min_y: i32) -> bool {
        Region::any_height_at_least(self, kind, min, max, min_y)
    }

    #[inline]
    fn biome(&self, position: [i32; 3]) -> Biome {
        Region::biome(self, position)
    }

    #[inline]
    fn generation(&self) -> Generation {
        *Region::generation(self)
    }

    #[inline(always)]
    fn seed(&self) -> i64 {
        Region::seed(self)
    }

    #[inline(always)]
    fn gen_depth(&self) -> i32 {
        Region::gen_depth(self)
    }

    #[inline]
    fn block_light(&self, position: [i32; 3]) -> i32 {
        Region::block_light(self, position)
    }
}

impl ShapeLevel for Region<'_> {
    fn schedule_block_tick(&mut self, position: [i32; 3], block: Block, _delay: i32) {
        Region::schedule_block_tick(self, position, block);
    }

    fn schedule_fluid_tick(&mut self, position: [i32; 3], fluid: FluidKind) {
        Region::schedule_fluid_tick(self, position, fluid);
    }

    fn has_block_tick(&self, position: [i32; 3], block: Block) -> bool {
        Region::has_block_tick(self, position, block)
    }

    fn reset_geyser_countdown(&mut self, position: [i32; 3]) {
        if let Some(BlockEntity::Loaded { data, .. }) = self.block_entity(position) {
            data.insert("countdown".to_owned(), Tag::Int(-1));
        }
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.level_random().next_int_bounded(bound)
    }

    fn control_input_signal(&self, position: [i32; 3], direction: Direction, only_diodes: bool) -> i32 {
        let state = Region::block(self, position);
        let rule = state.block().redstone_rule();
        let comparator_signal = || {
            if !crate::feature::blocks::flag(state, "powered") {
                return 0;
            }
            if crate::feature::blocks::property(state, "facing").and_then(Direction::from_name) != Some(direction) {
                return 0;
            }
            match self.block_entity_ref(position) {
                Some(BlockEntity::Loaded { data, .. }) => data.int("OutputSignal").unwrap_or(0),
                _ => 0,
            }
        };
        if only_diodes {
            return match rule {
                RedstoneRule::Repeater => state.direct_signal(direction),
                RedstoneRule::Comparator => comparator_signal(),
                _ => 0,
            };
        }
        if state.block() == *REDSTONE_BLOCK {
            return 15;
        }
        match rule {
            RedstoneRule::Wire => crate::feature::shape::wire::power(state),
            RedstoneRule::Comparator => comparator_signal(),
            _ if state.is_signal_source() => state.direct_signal(direction),
            _ => 0,
        }
    }

    fn release_bees(&mut self, position: [i32; 3]) {
        let occupied = match self.block_entity(position) {
            Some(BlockEntity::Beehive { bees }) => !bees.is_empty(),
            Some(BlockEntity::Loaded { data, .. }) => data.list("bees").is_some_and(|bees| !bees.is_empty()),
            _ => false,
        };
        if occupied {
            ReportedException::throw(FEATURE_PLACEMENT, ReportedException::null_invoke(LEVEL_ATTRIBUTES, "level"));
        }
    }

    fn jukebox_playlist_mode(&mut self, position: [i32; 3]) -> bool {
        let above = Direction::Up.relative(position);
        let state = self.block(above);
        let container = self.block_entity(above).is_some_and(|entity| entity.is_container());
        shape::holds_jukebox_playlist(state, container)
    }
}

impl FeatureLevel for Region<'_> {
    type Random = WorldgenRandom;

    fn set_block(&mut self, _random: &mut WorldgenRandom, position: [i32; 3], state: BlockState, flags: u32) -> bool {
        Region::set_block(self, position, state, flags)
    }

    fn update_shape(
        &mut self,
        _random: &mut WorldgenRandom,
        state: BlockState,
        position: [i32; 3],
        direction: Direction,
        neighbor: BlockState,
    ) -> BlockState {
        shape::update_shape(self, state, position, direction, neighbor)
    }

    fn is_beehive(&mut self, position: [i32; 3]) -> bool {
        matches!(self.block_entity(position), Some(BlockEntity::Beehive { .. }))
    }

    fn store_bee(&mut self, position: [i32; 3], ticks_in_hive: i32) {
        if let Some(BlockEntity::Beehive { bees }) = self.block_entity(position) {
            bees.push(ticks_in_hive);
        }
    }

    fn schedule_tick(&mut self, position: [i32; 3], block: Block, _delay: i32) {
        Region::schedule_block_tick(self, position, block);
    }

    fn next_level_boolean(&mut self, _random: &mut WorldgenRandom) -> bool {
        self.level_random().next_boolean()
    }

    fn place_feature(&mut self, random: &mut WorldgenRandom, feature: FeatureId, origin: [i32; 3]) -> bool {
        kinds::place(feature, self, random, origin)
    }

    fn mark_for_post_processing(&mut self, position: [i32; 3], _: PosKind) {
        Region::mark_for_post_processing(self, position);
    }

    fn destroy_block(&mut self, _random: &mut WorldgenRandom, _position: [i32; 3]) {
        unreachable!("world generation places no planted fungus")
    }

    #[inline]
    fn ensure_can_write(&self, position: [i32; 3]) -> bool {
        Region::ensure_can_write(self, position)
    }

    #[inline]
    fn set_section_block(&mut self, position: [i32; 3], state: BlockState) {
        Region::set_section_block(self, position, state);
    }

    #[inline]
    fn place_ore_column(
        &mut self,
        def: &crate::feature::defs::OreDef,
        random: &mut WorldgenRandom,
        x: i32,
        z: i32,
        y_min: i32,
        y_max: i32,
        skip_air: bool,
        last_hit: &mut (BlockState, usize),
        last_miss: &mut Option<BlockState>,
    ) -> u32 {
        if let Some(placed) = Region::place_ore_column_fast(self, def, random, x, z, y_min, y_max, skip_air, last_hit, last_miss) {
            return placed;
        }
        let mut placed = 0;
        let whole_column = self.ensure_can_write([x, y_min, z]) && (y_max == y_min || self.ensure_can_write([x, y_max, z]));
        for y in y_min..=y_max {
            let position = [x, y, z];
            if !whole_column && !self.ensure_can_write(position) {
                continue;
            }
            let state = Region::section_block(self, position);
            if *last_miss == Some(state) {
                continue;
            }
            let matched = if last_hit.1 != usize::MAX && state == last_hit.0 {
                Some(last_hit.1)
            } else {
                let found = def.targets.iter().position(|target| target.target.test(state, position, random));
                match found {
                    Some(idx) => *last_hit = (state, idx),
                    None => *last_miss = Some(state),
                }
                found
            };
            if let Some(idx) = matched {
                let keep = def.discard_chance <= 0.0
                    || (def.discard_chance < 1.0 && random.next_float() >= def.discard_chance)
                    || !Direction::ALL.iter().any(|dir| Region::section_block(self, dir.relative(position)).is_air());
                if keep {
                    Region::set_section_block(self, position, def.targets[idx].state.get());
                    placed += 1;
                }
            }
        }
        placed
    }

    fn schedule_fluid_tick(&mut self, position: [i32; 3], fluid: FluidKind, _delay: i32) {
        Region::schedule_fluid_tick(self, position, fluid);
    }

    fn add_entity(&mut self, entity: ChunkEntity) {
        Region::add_entity(self, entity);
    }

    fn set_loot_table(&mut self, position: [i32; 3], table: &'static str, seed: &mut dyn FnMut() -> i64) {
        let Some(kind) = self.block(position).block_entity_type() else {
            return;
        };
        let Some(entity) = self.block_entity(position) else {
            return;
        };
        let seed = seed();
        match entity {
            BlockEntity::Loaded { data, .. } => {
                data.insert("LootTable".to_owned(), Tag::String(table.to_owned()));
                data.insert("LootTableSeed".to_owned(), Tag::Long(seed));
            }
            _ => *entity = BlockEntity::Container { kind, loot_table: Some((table, seed)) },
        }
    }

    fn set_spawner_entity(&mut self, random: &mut WorldgenRandom, position: [i32; 3], entity: fn(&mut WorldgenRandom) -> &'static str) -> bool {
        let Some(BlockEntity::Spawner { entity: spawned }) = self.block_entity(position) else {
            return false;
        };
        *spawned = Some(entity(random));
        true
    }

    fn set_gateway_exit(&mut self, position: [i32; 3], target: [i32; 3], exact: bool) {
        if let Some(BlockEntity::Gateway { exit, exact: stored }) = self.block_entity(position) {
            *exit = Some(target);
            *stored = exact;
        }
    }
}
