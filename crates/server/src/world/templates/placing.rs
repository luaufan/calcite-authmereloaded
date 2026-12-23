use std::mem;
use std::sync::LazyLock;

use calcite_data::{Block, BlockState, FluidState};
use calcite_nbt::{Compound, Tag};
use calcite_random::LegacyRandom;
use calcite_worldgen::feature::traits::{Fluid, FluidKind};
use calcite_worldgen::seeding::AnyRandom;
use calcite_worldgen::template::classes::is_randomizable_container;
use calcite_worldgen::template::geometry::{Mirror, Rotation};
use calcite_worldgen::template::processor::Processor;
use calcite_worldgen::template::{Bystanders, PlaceSettings, SettingsRandom, SpawnedEntity, Target, TemplateLevel, place_in_world, template_id};

use super::super::Level;
use super::super::block_entities::Loading;
use super::super::blocks::{Pos, named};
use super::super::features::Growing;

const BARRIER_FLAGS: u32 = 820;
const LOOT_TABLE_SEED: &str = "LootTableSeed";

static BARRIER: LazyLock<Block> = LazyLock::new(|| named("minecraft:barrier"));

pub struct TemplatePlacement {
    pub mirror: Mirror,
    pub rotation: Rotation,
    pub pivot: Pos,
    pub ignore_entities: bool,
    pub known_shape: bool,
    pub integrity: Option<(f32, LegacyRandom)>,
    pub flags: u32,
}

impl Level {
    pub fn place_template(&mut self, id: &str, position: Pos, placement: &mut TemplatePlacement, random: &mut LegacyRandom) -> Option<Vec<Compound>> {
        let rot = placement.integrity.as_ref().map(|&(integrity, _)| Processor::BlockRot { rottable: None, integrity });
        let settings = PlaceSettings {
            mirror: placement.mirror,
            rotation: placement.rotation,
            pivot: placement.pivot,
            ignore_entities: placement.ignore_entities,
            bounding_box: None,
            apply_waterlogging: true,
            known_shape: placement.known_shape,
            finalize_entities: false,
            processors: rot.iter().collect(),
        };
        let settings_random = match &mut placement.integrity {
            Some((_, random)) => SettingsRandom::Own(random),
            None => SettingsRandom::Positional,
        };
        let flags = placement.flags;
        self.with_own_random(random, |level, random| {
            let mut target = Target { level: &mut *level, random, settings_random, spawning: None };
            let placed = place_in_world(template_id(id), position, position, &settings, &mut target, flags);
            placed.then(|| level.take_template_entities())
        })
    }
}

impl TemplateLevel for Growing<'_> {
    fn set_barrier(&mut self, random: &mut LegacyRandom, pos: Pos) {
        self.with_random(random, |level| level.set_block(pos, BARRIER.default_state(), BARRIER_FLAGS));
    }

    fn load_block_entity(&mut self, pos: Pos, _state: BlockState, mut tag: Compound, loot_seed: &mut dyn FnMut() -> i64) {
        let level = self.level();
        let Some(entity) = level.block_entity_mut(pos) else {
            return;
        };
        if is_randomizable_container(entity.kind) {
            tag.insert(LOOT_TABLE_SEED.to_owned(), Tag::Long(loot_seed()));
        }
        entity.load(&tag, Loading::InLevel);
        level.loaded_in_level(pos);
    }

    fn place_liquid(&mut self, random: &mut LegacyRandom, pos: Pos, state: BlockState, fluid: Fluid) -> bool {
        self.with_random(random, |level| level.place_liquid(pos, state, fluid_state(fluid)))
    }

    fn update_neighbors_at(&mut self, random: &mut LegacyRandom, pos: Pos, block: Block) {
        self.with_random(random, |level| level.update_neighbors_at(pos, block));
    }

    fn set_changed(&mut self, pos: Pos) {
        let level = self.level();
        if level.block_entity(pos).is_some() {
            level.block_entity_changed(pos);
        }
    }

    fn skip_entity(&mut self, id: &str) {
        crate::log::warn(&format!("Skipping Entity with id {id}"));
    }

    fn add_template_entity(&mut self, entity: SpawnedEntity) {
        self.keep_template_entity(entity.tag);
    }

    fn join(&mut self, entity: SpawnedEntity) -> Option<SpawnedEntity> {
        self.bystanders().join(entity)
    }

    fn with_level_random<T>(&mut self, random: &mut LegacyRandom, draw: impl FnOnce(&mut AnyRandom) -> T) -> T {
        self.with_shared_random(random, |shared| {
            let mut wrapped = AnyRandom::Legacy(mem::replace(shared, LegacyRandom::new(0)));
            let drawn = draw(&mut wrapped);
            let AnyRandom::Legacy(back) = wrapped else {
                unreachable!("the level random stays a legacy random")
            };
            *shared = back;
            drawn
        })
    }

    fn inhabited_time(&self, pos: Pos) -> i64 {
        self.level_ref().inhabited_time((pos[0] >> 4, pos[2] >> 4)).unwrap_or(0)
    }

    fn with_bystanders<T>(&mut self, random: &mut LegacyRandom, draw: impl FnOnce(&mut AnyRandom, &dyn Bystanders) -> T) -> T {
        let bystanders = self.bystanders();
        self.with_level_random(random, |level_random| draw(level_random, bystanders))
    }

    fn structures_standing_at(&self, pos: Pos) -> Vec<usize> {
        self.level_ref().structures_with_piece_at(pos)
    }
}

fn fluid_state(fluid: Fluid) -> FluidState {
    let kind = match fluid.kind {
        FluidKind::Empty => return FluidState::EMPTY,
        FluidKind::Water => crate::world::fluids::water(),
        FluidKind::Lava => crate::world::fluids::lava(),
    };
    if fluid.source { kind.source_state() } else { kind.flowing_state(fluid.amount) }
}
