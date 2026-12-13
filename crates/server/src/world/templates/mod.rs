mod capture;
mod manager;
mod nbt;
mod paths;
mod placing;

use calcite_data::Block;
use calcite_nbt::Compound;

use super::Level;
use super::blocks::Pos;

pub use calcite_worldgen::template::{TemplateBlock, TemplateEntity};
pub use manager::{Loaded, SharedTemplates};
pub use placing::TemplatePlacement;

pub struct TemplateCapture<'a> {
    pub id: &'a str,
    pub position: Pos,
    pub size: [i32; 3],
    pub author: &'a str,
    pub ignored: &'a [Block],
}

pub enum TemplateEffect {
    Capture { id: String, min: Pos, max: Pos },
    Spawn(Vec<Compound>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureTemplate {
    pub size: [i32; 3],
    pub palettes: Vec<Vec<TemplateBlock>>,
    pub entities: Vec<TemplateEntity>,
    pub author: String,
}

impl Level {
    pub fn fill_template(&mut self, capture: &TemplateCapture) -> Option<(Pos, Pos)> {
        let captured = self.capture_template_blocks(capture.position, capture.size, capture.ignored);
        let templates = self.templates.clone();
        let mut template = StructureTemplate { author: capture.author.to_owned(), ..StructureTemplate::default() };
        let bounds = captured.map(|captured| {
            template.size = capture.size;
            template.palettes = vec![captured.blocks];
            (captured.min, captured.max)
        });
        templates.lock().store(capture.id, template);
        bounds
    }
}
