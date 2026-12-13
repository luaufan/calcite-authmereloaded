use calcite_random::RandomSource;

use crate::feature::LevelReader;
use crate::template::edges::{Placed, update_placed};
use crate::template::entities::{self, Finalize, SpawnedEntity};
use crate::template::fluids::Fluids;
use crate::template::geometry::{BoundingBox, Mirror, Rotation, offset, transform};
use crate::template::level::TemplateLevel;
use crate::template::processor::{Context, Processed, Processor, TagRef};
use crate::template::states::{mirror, rotate};
use crate::template::{Template, TemplateId, random_palette, template};

pub struct PlaceSettings<'p> {
    pub mirror: Mirror,
    pub rotation: Rotation,
    pub pivot: [i32; 3],
    pub ignore_entities: bool,
    pub bounding_box: Option<BoundingBox>,
    pub apply_waterlogging: bool,
    pub known_shape: bool,
    pub finalize_entities: bool,
    pub processors: Vec<&'p Processor>,
}

pub struct Spawning<'w> {
    pub entities: &'w mut Vec<SpawnedEntity>,
    pub finalize: Finalize,
}

pub enum SettingsRandom<'w, R> {
    Positional,
    Placement,
    Own(&'w mut R),
}

pub struct Target<'w, L: TemplateLevel> {
    pub level: &'w mut L,
    pub random: &'w mut L::Random,
    pub settings_random: SettingsRandom<'w, L::Random>,
    pub spawning: Option<Spawning<'w>>,
}

impl PlaceSettings<'_> {
    pub fn is_inside(&self, pos: [i32; 3]) -> bool {
        self.bounding_box.is_none_or(|bounding_box| bounding_box.is_inside(pos))
    }
}

pub fn process_blocks<L: LevelReader, R: RandomSource>(context: &mut Context<L, R>, settings: &PlaceSettings, palette: usize) -> Vec<Processed> {
    let template = context.template;
    let only_in_chunk = !settings.processors.iter().any(|processor| processor.evaluates_entire_piece());
    let mut processed = Vec::new();
    let mut originals = Vec::new();
    for info in template.blocks(palette) {
        let pos = offset(transform(info.pos, settings.mirror, settings.rotation, settings.pivot), context.position);
        if only_in_chunk && !settings.is_inside(pos) {
            continue;
        }
        let tag = info.tag.map_or(TagRef::None, TagRef::Template);
        let mut current = Some(Processed { pos, state: info.state, tag });
        for processor in &settings.processors {
            let Some(each) = current else {
                break;
            };
            current = processor.process(context, info.pos, each);
        }
        if let Some(each) = current {
            processed.push(each);
            originals.push(info.pos);
        }
    }
    for processor in &settings.processors {
        processor.finalize(context, &originals, &mut processed);
    }
    processed
}

fn settings_random<'r, R>(settings: &'r mut SettingsRandom<'_, R>, placement: &'r mut R) -> Option<&'r mut R> {
    match settings {
        SettingsRandom::Positional => None,
        SettingsRandom::Placement => Some(placement),
        SettingsRandom::Own(random) => Some(&mut **random),
    }
}

fn pick_palette<R: RandomSource>(template: &Template, position: [i32; 3], random: Option<&mut R>) -> usize {
    match random {
        Some(random) => random.next_int_bounded(template.palette_count() as i32) as usize,
        None => random_palette(template.palette_count(), position),
    }
}

pub fn place_in_world<L: TemplateLevel>(id: TemplateId, position: [i32; 3], reference: [i32; 3], settings: &PlaceSettings, target: &mut Target<L>, flags: u32) -> bool {
    let template = template(id);
    let template = &*template;
    if template.palette_count() == 0 {
        return false;
    }
    let Target { level, random, settings_random: own, spawning } = target;
    let palette = pick_palette(template, position, settings_random(own, random));
    let has_entities = !settings.ignore_entities && !template.entities.is_empty();
    if template.block_count(palette) == 0 && !has_entities || template.size.iter().any(|&size| size < 1) {
        return false;
    }
    let mut context = Context { level: &mut **level, template, position, reference, random: settings_random(own, random) };
    let processed = process_blocks(&mut context, settings, palette);
    let mut fluids = Fluids::new(settings.apply_waterlogging);
    let mut placed = Vec::new();
    for info in processed {
        if !settings.is_inside(info.pos) {
            continue;
        }
        let previous = fluids.before(&mut **level, info.pos);
        let state = rotate(mirror(info.state, settings.mirror), settings.rotation);
        let has_tag = !matches!(info.tag, TagRef::None);
        if has_tag {
            level.set_barrier(random, info.pos);
        }
        if !level.set_block(random, info.pos, state, flags) {
            continue;
        }
        placed.push(Placed { pos: info.pos, has_tag });
        if let Some(tag) = info.tag.into_owned(template) {
            level.load_block_entity(info.pos, state, tag, &mut || random.next_long());
        }
        fluids.after(&mut **level, random, info.pos, state, previous);
    }
    fluids.fill(&mut **level, random);
    update_placed(&mut **level, random, &placed, settings.known_shape, flags);
    if !settings.ignore_entities {
        entities::place(template, position, settings, (&mut **level, &mut **random), spawning.as_mut());
    }
    true
}
