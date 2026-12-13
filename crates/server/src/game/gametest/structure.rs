use calcite_data::Block;
use calcite_nbt::Tag;
use calcite_random::{LegacyRandom, unique_seed};
use calcite_worldgen::template::geometry::{Mirror, Rotation};

use super::super::Game;
use super::bounds::TestBox;
use super::info::InfoId;
use super::registry::{ROTATIONS, test_instance};
use super::space::test_instance_at;
use crate::game::text::{Text, compound};
use crate::world::block_entities::{Data, TestData, TestInstance};
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::templates::{Loaded, StructureTemplate, TemplatePlacement};

pub const CLEARED: &str = "cleared";
pub const RUNNING: &str = "running";
pub const FINISHED: &str = "finished";
const PLACE_FLAGS: u32 = 818;

fn block(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block"))
}

pub fn start_corner(test: &TestBox) -> Pos {
    let [x, y, z] = test.structure_pos();
    let [size_x, _, size_z] = test.size;
    match test.rotation {
        1 => [x + size_z - 1, y, z],
        2 => [x + size_x - 1, y, z + size_z - 1],
        3 => [x, y, z + size_x - 1],
        _ => [x, y, z],
    }
}

impl Game {
    pub(in crate::game) fn test_template(&self, test: &str) -> Option<StructureTemplate> {
        let structure = test_instance(test)?.structure;
        self.shared.world.templates.lock().get(&structure).map(Loaded::structure)
    }

    fn test_structure(&self, test: &str) -> Option<String> {
        let structure = test_instance(test)?.structure;
        self.shared.world.templates.lock().get(&structure).is_some().then_some(structure)
    }

    pub(in crate::game) fn change_test_data(&mut self, level: usize, pos: Pos, change: impl FnOnce(&mut TestInstance)) {
        let world_level = &mut self.shared.world.levels[level];
        let Some(entity) = world_level.block_entity_mut(pos) else {
            return;
        };
        let Data::TestInstance(test) = &mut entity.data else {
            return;
        };
        change(test);
        world_level.block_entity_changed(pos);
        world_level.send_block_updated(pos);
    }

    pub(in crate::game) fn set_test_status(&mut self, level: usize, pos: Pos, status: &'static str) {
        self.change_test_data(level, pos, |test| {
            test.data.status = status;
            test.data.error_message = None;
        });
    }

    pub(in crate::game) fn set_test_error(&mut self, level: usize, pos: Pos, message: Tag) {
        self.change_test_data(level, pos, |test| {
            test.data.status = FINISHED;
            test.data.error_message = Some(message);
        });
    }

    pub(in crate::game) fn mark_test_error(&mut self, id: InfoId, at: Pos, message: Tag) {
        let marker = compound(vec![("pos", Tag::IntArray(at.to_vec())), ("text", message)]);
        self.change_info_test(id, |test| test.errors.push(marker));
    }

    pub(in crate::game) fn clear_test_errors(&mut self, level: usize, pos: Pos) {
        if test_instance_at(&self.shared.world.levels[level], pos).is_some_and(|test| !test.errors.is_empty()) {
            self.change_test_data(level, pos, |test| test.errors.clear());
        }
    }

    pub(in crate::game) fn prepare_test_structure(&mut self, id: InfoId) -> bool {
        let info = &self.game_tests.infos[id];
        let (level, Some(pos), rotation, test) = (info.level, info.block, info.extra_rotation, info.test.id.clone()) else {
            return false;
        };
        if !self.create_test_instance_block(level, pos, rotation, &test) {
            return false;
        }
        self.game_tests.infos[id].kept = None;
        self.keep_test_instance(id);
        self.place_test_info_structure(id, level, pos);
        true
    }

    fn create_test_instance_block(&mut self, level: usize, pos: Pos, rotation: usize, test: &str) -> bool {
        self.shared.world.levels[level].load_chunk_at(pos);
        self.shared.world.levels[level].set_block(pos, block("minecraft:test_instance_block").default_state(), UPDATE_ALL);
        if test_instance_at(&self.shared.world.levels[level], pos).is_none() {
            return false;
        }
        let size = self.test_template(test).map_or([1, 1, 1], |template| template.size);
        let data = TestData {
            test: Some(test.to_owned()),
            size,
            rotation: ROTATIONS[rotation],
            ignore_entities: false,
            status: CLEARED,
            error_message: None,
        };
        self.change_test_data(level, pos, |instance| instance.data = data);
        true
    }

    fn place_test_info_structure(&mut self, id: InfoId, level: usize, pos: Pos) {
        if self.game_tests.infos[id].placed {
            return;
        }
        self.keep_test_instance(id);
        if !self.place_test_structure(level, pos) {
            let failure = Text::translatable("test.error.structure.failure", vec![Tag::String(self.game_tests.infos[id].test.id.clone())]);
            self.game_tests.infos[id].fail_with(failure.into_tag());
        }
        self.game_tests.infos[id].placed = true;
        let Some(test) = self.info_test_box(id) else {
            return;
        };
        self.encase_structure(level, &test);
        let area = test.test_box();
        let world_level = &mut self.shared.world.levels[level];
        world_level.clear_block_ticks_in(area.min, area.max);
        world_level.clear_block_events_in(area.min, area.max);
        let report = self.game_tests.infos[id].report;
        if let Some(runner) = self.runner() {
            runner.reports[report].0 += 1;
        }
    }

    pub(in crate::game) fn place_test_structure(&mut self, level: usize, pos: Pos) -> bool {
        let Some(instance) = test_instance_at(&self.shared.world.levels[level], pos).cloned() else {
            return false;
        };
        let Some(structure) = instance.data.test.as_deref().and_then(|test| self.test_structure(test)) else {
            return false;
        };
        let test = TestBox::of(pos, &instance);
        let start = start_corner(&test);
        self.force_test_chunks(level, &test);
        self.clear_space_for_structure(level, &test.test_box());
        for entity in self.entities[level].search(&test.test_box().aabb()) {
            self.discard_entity(level, entity);
        }
        let mut placement = TemplatePlacement {
            mirror: Mirror::None,
            rotation: Rotation::ALL[test.rotation],
            pivot: [0; 3],
            ignore_entities: instance.data.ignore_entities,
            known_shape: true,
            integrity: None,
            flags: PLACE_FLAGS,
        };
        let mut random = LegacyRandom::new(unique_seed());
        self.place_template(level, &structure, start, &mut placement, &mut random);
        self.send_level_events(level);
        true
    }

    fn force_test_chunks(&mut self, level: usize, test: &TestBox) {
        let forced = test.structure_box();
        let reached = forced.inflated(test.padding.max(1));
        let world_level = &mut self.shared.world.levels[level];
        for x in forced.min[0] >> 4..=forced.max[0] >> 4 {
            for z in forced.min[2] >> 4..=forced.max[2] >> 4 {
                world_level.chunk_map.set_forced((x, z), true);
            }
        }
        for x in reached.min[0] >> 4..=reached.max[0] >> 4 {
            for z in reached.min[2] >> 4..=reached.max[2] >> 4 {
                world_level.load_chunk((x, z));
            }
        }
    }

    pub(in crate::game) fn encase_structure(&mut self, level: usize, test: &TestBox) {
        let (barrier, instance) = (block("minecraft:barrier"), block("minecraft:test_instance_block"));
        let world_level = &mut self.shared.world.levels[level];
        for pos in test.boundary() {
            if world_level.block(pos).block() != instance {
                world_level.set_block(pos, barrier.default_state(), UPDATE_ALL);
            }
        }
    }

    pub(in crate::game) fn unforce_all_chunks(&mut self, level: usize) {
        let chunk_map = &mut self.shared.world.levels[level].chunk_map;
        for pos in chunk_map.forced() {
            chunk_map.set_forced(pos, false);
        }
    }
}
