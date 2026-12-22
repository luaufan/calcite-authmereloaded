pub mod classes;
mod decode;
mod edges;
mod entities;
pub mod final_state;
mod fluids;
mod hanging;
pub mod geometry;
mod jigsaws;
mod level;
mod palette_blocks;
mod place;
pub mod processor;
pub mod states;
mod store;
mod tuning;

use calcite_data::BlockState;
use calcite_nbt::Compound;
use calcite_random::{LegacyRandom, RandomSource, position_seed};

pub use decode::{Decoded, decode, decode_file, ordered, upgraded};
pub use entities::{Bystanders, Conditions, Finalize, FinalizeEntity, Nobody, Site, SpawnedEntity, draw_finalize, finalize_spawn, placed_entity};
pub use jigsaws::JigsawInfo;
pub use level::TemplateLevel;
pub use place::{PlaceSettings, SettingsRandom, Spawning, Target, place_in_world};
pub use store::{Loader, forget, forget_all, install_loader, template, template_id, template_name};

use palette_blocks::{NO_TAG, PaletteBlocks};

pub type TemplateId = crate::names::NameId;

#[derive(Clone, Copy, Debug)]
pub struct BlockInfo {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub tag: Option<u16>,
}

pub struct EntityInfo {
    pub pos: [f64; 3],
    pub block_pos: [i32; 3],
    pub tag: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TemplateBlock {
    pub pos: [i32; 3],
    pub state: BlockState,
    pub nbt: Option<Compound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TemplateEntity {
    pub pos: [f64; 3],
    pub block_pos: [i32; 3],
    pub nbt: Compound,
}

#[derive(Default)]
pub struct Template {
    pub size: [i32; 3],
    palettes: Vec<PaletteBlocks>,
    pub entities: Vec<EntityInfo>,
    tags: Vec<Compound>,
    final_states: Vec<Option<BlockState>>,
    jigsaws: Vec<Vec<JigsawInfo>>,
}

impl Template {
    pub fn new(size: [i32; 3], palettes: Vec<Vec<TemplateBlock>>, entities: Vec<TemplateEntity>) -> Template {
        let mut template = Template { size, ..Template::default() };
        for palette in palettes {
            let mut blocks = Vec::with_capacity(palette.len());
            let mut jigsaws = Vec::new();
            for block in palette {
                let tag = block.nbt.map(|nbt| {
                    if let Some(jigsaw) = JigsawInfo::parse(block.pos, block.state, &nbt) {
                        jigsaws.push(jigsaw);
                    }
                    template.push_tag(nbt, block.state)
                });
                blocks.push(BlockInfo { pos: block.pos, state: block.state, tag });
            }
            template.palettes.push(PaletteBlocks::new(blocks));
            template.jigsaws.push(jigsaws);
        }
        for entity in entities {
            let tag = template.push_tag(entity.nbt, BlockState::AIR);
            template.entities.push(EntityInfo { pos: entity.pos, block_pos: entity.block_pos, tag });
        }
        template
    }

    fn push_tag(&mut self, nbt: Compound, state: BlockState) -> u16 {
        let final_state = (state.block() == crate::block!("minecraft:jigsaw"))
            .then(|| final_state::parse_for_block(nbt.string("final_state").unwrap_or("minecraft:air")))
            .flatten();
        self.final_states.push(final_state);
        self.tags.push(nbt);
        u16::try_from(self.tags.len() - 1).ok().filter(|&tag| tag != NO_TAG).expect("a template has fewer than 65535 tags")
    }

    pub fn palette_count(&self) -> usize {
        self.palettes.len()
    }

    pub fn block_count(&self, palette: usize) -> usize {
        self.palettes[palette].len()
    }

    pub fn blocks(&self, palette: usize) -> impl Iterator<Item = BlockInfo> + '_ {
        self.palettes[palette].iter()
    }

    pub fn jigsaws(&self, palette: usize) -> &[JigsawInfo] {
        &self.jigsaws[palette]
    }

    pub fn tag(&self, index: u16) -> &Compound {
        &self.tags[usize::from(index)]
    }

    pub fn final_state(&self, index: u16) -> Option<BlockState> {
        self.final_states[usize::from(index)]
    }

    pub fn parts(&self) -> (Vec<Vec<TemplateBlock>>, Vec<TemplateEntity>) {
        let palettes = self
            .palettes
            .iter()
            .map(|palette| palette.iter().map(|info| TemplateBlock { pos: info.pos, state: info.state, nbt: info.tag.map(|tag| self.tag(tag).clone()) }).collect())
            .collect();
        let entities = self.entities.iter().map(|entity| TemplateEntity { pos: entity.pos, block_pos: entity.block_pos, nbt: self.tag(entity.tag).clone() }).collect();
        (palettes, entities)
    }
}

pub fn random_palette(count: usize, [x, y, z]: [i32; 3]) -> usize {
    if count == 1 {
        return 0;
    }
    LegacyRandom::new(position_seed(x, y, z)).next_int_bounded(count as i32) as usize
}
