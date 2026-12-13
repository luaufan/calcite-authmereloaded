use calcite_nbt::Compound;
use calcite_random::LegacyRandom;

use super::entities::mob::dragon;
use super::entities::{Behavior, create_entity, hanging, read_kind, report_problems};
use super::value_input::Input;
use super::{Game, Problems};
use crate::physics::Aabb;
use crate::world::blocks::Pos;
use crate::world::templates::{TemplateCapture, TemplateEffect, TemplateEntity, TemplatePlacement};

const TEMPLATE_LOGGER: &str = "net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate";

impl Game {
    pub(in crate::game) fn fill_template(&mut self, level: usize, capture: &TemplateCapture, include_entities: bool) {
        let Some((min, max)) = self.shared.world.levels[level].fill_template(capture) else {
            return;
        };
        if include_entities {
            self.capture_template_entities(level, capture.id, min, max);
        }
    }

    pub(in crate::game) fn place_template(
        &mut self,
        level: usize,
        id: &str,
        position: Pos,
        placement: &mut TemplatePlacement,
        random: &mut LegacyRandom,
    ) -> bool {
        let Some(entities) = self.shared.world.levels[level].place_template(id, position, placement, random) else {
            return false;
        };
        self.add_worldgen_entities(level);
        self.spawn_template_entities(level, entities);
        true
    }

    pub(in crate::game) fn template_effect(&mut self, level: usize, effect: TemplateEffect) {
        match effect {
            TemplateEffect::Capture { id, min, max } => self.capture_template_entities(level, &id, min, max),
            TemplateEffect::Spawn(tags) => self.spawn_template_entities(level, tags),
        }
    }

    fn capture_template_entities(&mut self, level: usize, id: &str, min: Pos, max: Pos) {
        let entities = self.template_entities(level, min, max);
        let templates = self.shared.world.templates.clone();
        templates.lock().set_entities(id, entities);
    }

    fn template_entities(&self, level: usize, min: Pos, max: Pos) -> Vec<TemplateEntity> {
        let store = &self.entities[level];
        let area = Aabb::new(min.map(f64::from), max.map(|value| f64::from(value + 1)));
        store
            .search(&area)
            .into_iter()
            .filter_map(|id| store.get(id).map(|entity| (id, entity)))
            .map(|(id, entity)| {
                let pos = [0, 1, 2].map(|axis| entity.body.position[axis] - f64::from(min[axis]));
                let block_pos = match &entity.behavior {
                    Behavior::Painting(painting) => [0, 1, 2].map(|axis| painting.hanging.pos[axis] - min[axis]),
                    _ => pos.map(|value| value.floor() as i32),
                };
                TemplateEntity { pos, block_pos, nbt: store.save_root(id).unwrap_or_default() }
            })
            .collect()
    }

    pub(in crate::game) fn spawn_template_entities(&mut self, level: usize, tags: Vec<Compound>) {
        let mut problems = Problems::new("");
        for tag in tags {
            self.spawn_saved(level, &tag, &mut problems);
        }
        report_problems(TEMPLATE_LOGGER, &problems);
    }

    fn spawn_saved(&mut self, level: usize, tag: &Compound, problems: &mut Problems) {
        let Some(kind) = read_kind(&mut Input::new(tag, problems)) else {
            return;
        };
        let Some(mut entity) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        for _ in 0..dragon::part_count(kind) {
            self.shared.next_entity_id();
        }
        entity.load_reporting(tag, problems);
        hanging::keep_placed_yaw(&mut entity, tag);
        self.spawn_entity(level, entity);
    }
}
