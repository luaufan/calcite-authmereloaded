use calcite_data::{Block, BlockState, Direction};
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

    fn is_server_level(&self) -> bool {
        false
    }

    fn block(&self, position: [i32; 3]) -> BlockState {
        Region::block(self, position)
    }

    fn min_y(&self) -> i32 {
        Region::min_y(self)
    }

    fn max_y(&self) -> i32 {
        Region::max_y(self)
    }

    fn raw_brightness(&self, position: [i32; 3]) -> i32 {
        Region::raw_brightness(self, position)
    }

    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        Region::height(self, kind, x, z)
    }

    fn biome(&self, position: [i32; 3]) -> Biome {
        Region::biome(self, position)
    }

    fn generation(&self) -> Generation {
        *Region::generation(self)
    }

    fn seed(&self) -> i64 {
        Region::seed(self)
    }

    fn gen_depth(&self) -> i32 {
        Region::gen_depth(self)
    }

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

    fn control_input_signal(&self, _position: [i32; 3], _direction: Direction, _only_diodes: bool) -> i32 {
        panic!("world generation reads no redstone signals")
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

    fn ensure_can_write(&self, position: [i32; 3]) -> bool {
        Region::ensure_can_write(self, position)
    }

    fn set_section_block(&mut self, position: [i32; 3], state: BlockState) {
        Region::set_section_block(self, position, state);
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
