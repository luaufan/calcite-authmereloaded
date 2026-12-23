use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};

use crate::biome::{Biome, biome};
use crate::biome_manager::BiomeMask;
use crate::block_biomes::BlockBiomes;
use crate::block_entity::BlockEntity;
use crate::blending::OldArea;
use crate::retrogen::Retrogen;
use crate::stored_blocks::{StoredSections, UnpackedBlocks};
use crate::tags::BlockTag;
use crate::ticks::Ticks;

pub const SECTION_SIZE: i32 = 16;
pub const SECTION_QUARTS: i32 = 4;
pub const SECTION_BLOCKS: usize = 4096;
pub const SECTION_BIOMES: usize = 64;
const COLUMNS: usize = 256;
const DEFAULT_BIOME: &str = "minecraft:plains";
const VOID_AIR: &str = "minecraft:void_air";
const MOTION_BLOCKING_TAG: &str = "minecraft:blocks_motion_in_heightmap";
const NO_LEAVES_TAG: &str = "minecraft:blocks_motion_in_heightmap_no_leaves";
const HEIGHTMAPS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChunkStatus {
    Empty,
    Biomes,
    Terrain,
    Features,
}

impl ChunkStatus {
    fn heightmaps_after(self) -> &'static [HeightmapKind] {
        match self {
            ChunkStatus::Empty | ChunkStatus::Biomes => &HeightmapKind::WORLDGEN,
            ChunkStatus::Terrain | ChunkStatus::Features => &HeightmapKind::FINAL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightmapKind {
    WorldSurfaceWg,
    WorldSurface,
    OceanFloorWg,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

impl HeightmapKind {
    pub const WORLDGEN: [HeightmapKind; 2] = [HeightmapKind::WorldSurfaceWg, HeightmapKind::OceanFloorWg];
    pub const FINAL: [HeightmapKind; 4] = [
        HeightmapKind::WorldSurface,
        HeightmapKind::OceanFloor,
        HeightmapKind::MotionBlocking,
        HeightmapKind::MotionBlockingNoLeaves,
    ];

    pub fn finished(self) -> HeightmapKind {
        match self {
            HeightmapKind::WorldSurfaceWg => HeightmapKind::WorldSurface,
            HeightmapKind::OceanFloorWg => HeightmapKind::OceanFloor,
            other => other,
        }
    }

    #[inline]
    pub fn is_opaque(self, state: BlockState) -> bool {
        let (motion, no_leaves) = heightmap_tags();
        self.is_opaque_with(state, motion, no_leaves)
    }

    #[inline(always)]
    fn is_opaque_with(self, state: BlockState, motion: &BlockTag, no_leaves: &BlockTag) -> bool {
        match self {
            HeightmapKind::WorldSurfaceWg | HeightmapKind::WorldSurface => !state.is_air(),
            HeightmapKind::OceanFloorWg | HeightmapKind::OceanFloor => motion.contains(state.block()),
            HeightmapKind::MotionBlocking => motion.contains(state.block()) || state.has_fluid(),
            HeightmapKind::MotionBlockingNoLeaves => no_leaves.contains(state.block()) || state.has_fluid(),
        }
    }
}

#[inline]
fn heightmap_tags() -> (&'static BlockTag, &'static BlockTag) {
    static MOTION: OnceLock<BlockTag> = OnceLock::new();
    static NO_LEAVES: OnceLock<BlockTag> = OnceLock::new();
    (
        MOTION.get_or_init(|| BlockTag::load(MOTION_BLOCKING_TAG)),
        NO_LEAVES.get_or_init(|| BlockTag::load(NO_LEAVES_TAG)),
    )
}

const LINEAR_BITS: u8 = 4;
pub const NARROW_BITS: u8 = 8;

enum Blocks {
    Air,
    Stored(Arc<dyn StoredSections>, usize),
    Narrow { palette: Vec<BlockState>, ids: Box<[u8; SECTION_BLOCKS]>, last: u8, bits: u8 },
    Wide(Box<[BlockState; SECTION_BLOCKS]>),
}

pub enum SectionPalette<'a> {
    Air,
    Stored,
    Narrow { palette: &'a [BlockState], ids: &'a [u8; SECTION_BLOCKS], bits: u8 },
    Wide(&'a [BlockState; SECTION_BLOCKS]),
}

impl Blocks {
    #[inline]
    fn get(&self, index: usize) -> BlockState {
        match self {
            Blocks::Air => BlockState::AIR,
            Blocks::Narrow { palette, ids, .. } => palette[usize::from(ids[index])],
            Blocks::Stored(stored, section) => stored.block_state(*section, index),
            Blocks::Wide(states) => states[index],
        }
    }

    #[inline]
    fn replace(&mut self, index: usize, state: BlockState) -> BlockState {
        match self {
            Blocks::Air if state == BlockState::AIR => BlockState::AIR,
            Blocks::Air => {
                let mut ids = Box::new([0u8; SECTION_BLOCKS]);
                ids[index] = 1;
                let mut palette = Vec::with_capacity(1 << LINEAR_BITS);
                palette.push(BlockState::AIR);
                palette.push(state);
                *self = Blocks::Narrow { palette, ids, last: 1, bits: LINEAR_BITS };
                BlockState::AIR
            }
            Blocks::Narrow { palette, ids, last, bits } => {
                let id = if palette[usize::from(*last)] == state {
                    usize::from(*last)
                } else {
                    match palette.iter().position(|&known| known == state) {
                        Some(id) => id,
                        None if palette.len() < 1 << *bits => {
                            palette.push(state);
                            palette.len() - 1
                        }
                        None => {
                            self.grow();
                            return self.replace(index, state);
                        }
                    }
                };
                let previous = palette[usize::from(ids[index])];
                ids[index] = id as u8;
                *last = id as u8;
                previous
            }
            Blocks::Wide(states) => std::mem::replace(&mut states[index], state),
            Blocks::Stored(..) => {
                self.unpack();
                self.replace(index, state)
            }
        }
    }

    fn unpack(&mut self) {
        let Blocks::Stored(stored, section) = self else {
            return;
        };
        *self = match stored.blocks(*section) {
            UnpackedBlocks::Ids { palette, bits, ids } => {
                let highest = ids.iter().copied().max().unwrap_or(0);
                assert!(usize::from(highest) < palette.len(), "every block id is in the palette");
                Blocks::Narrow { palette, ids, last: 0, bits }
            }
            UnpackedBlocks::States(states) => Blocks::Wide(states),
        };
    }

    #[cold]
    fn grow(&mut self) {
        let Blocks::Narrow { palette, ids, last, bits } = self else {
            return;
        };
        if *bits == 0 {
            palette.reserve((1 << LINEAR_BITS) - palette.len());
            *bits = LINEAR_BITS;
            return;
        }
        let grown = (*bits + 1).max(LINEAR_BITS);
        if grown > NARROW_BITS {
            *self = Blocks::Wide(Box::new(std::array::from_fn(|slot| palette[usize::from(ids[slot])])));
            return;
        }
        let mut rebuilt: Vec<BlockState> = Vec::with_capacity(1 << grown);
        let mut remap = [u8::MAX; 1 << NARROW_BITS];
        for id in ids.iter_mut() {
            let old = usize::from(*id);
            if remap[old] == u8::MAX {
                remap[old] = match rebuilt.iter().position(|&known| known == palette[old]) {
                    Some(found) => found as u8,
                    None => {
                        rebuilt.push(palette[old]);
                        (rebuilt.len() - 1) as u8
                    }
                };
            }
            *id = remap[old];
        }
        *palette = rebuilt;
        *last = 0;
        *bits = grown;
    }
}

#[derive(Clone)]
pub struct ChunkBiomeView {
    min_y: i32,
    sections: Vec<BlockBiomes>,
}

impl ChunkBiomeView {
    pub fn biome(&self, x: i32, y: i32, z: i32) -> Biome {
        let y = y.clamp(self.min_y, self.min_y + self.sections.len() as i32 * SECTION_SIZE - 1);
        self.sections[((y - self.min_y) >> 4) as usize].get(x, y, z)
    }

    pub(crate) fn fill_column_runs(&self, x: i32, z: i32, out: &mut Vec<(Biome, i32)>) {
        out.clear();
        for (section_idx, section) in self.sections.iter().enumerate() {
            let sec_y = self.min_y + (section_idx as i32) * SECTION_SIZE;
            if section.bits() == 0 {
                let biome = section.palette()[0];
                if out.last().is_none_or(|&(prev, _)| prev != biome) {
                    let start = if out.is_empty() { i32::MIN } else { sec_y };
                    out.push((biome, start));
                }
            } else {
                for ly in 0..SECTION_SIZE {
                    let biome = section.get(x, ly, z);
                    if out.last().is_none_or(|&(prev, _)| prev != biome) {
                        let start = if out.is_empty() { i32::MIN } else { sec_y + ly };
                        out.push((biome, start));
                    }
                }
            }
        }
    }
}

pub struct Section {
    blocks: Blocks,
    biomes: SectionBiomes,
    non_empty: u16,
    written: bool,
}

enum SectionBiomes {
    Own(BlockBiomes),
    Stored(Arc<dyn StoredSections>, usize, OnceLock<BlockBiomes>),
}

impl SectionBiomes {
    #[inline]
    fn get(&self) -> &BlockBiomes {
        match self {
            SectionBiomes::Own(biomes) => biomes,
            SectionBiomes::Stored(stored, section, unpacked) => unpacked.get_or_init(|| stored.biomes(*section)),
        }
    }

    fn visit(&self, visit: &mut dyn FnMut(Biome)) {
        match self {
            SectionBiomes::Own(biomes) => biomes.palette().iter().copied().for_each(visit),
            SectionBiomes::Stored(stored, section, _) => stored.visit_biomes(*section, visit),
        }
    }
}

impl Section {
    #[inline]
    pub fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.blocks.get(block_index(x, y, z))
    }

    pub fn block_ids(&self, out: &mut [u32; SECTION_BLOCKS]) {
        match &self.blocks {
            Blocks::Air => out.fill(u32::from(BlockState::AIR.id())),
            Blocks::Narrow { palette, ids, .. } => {
                for (value, &id) in out.iter_mut().zip(ids.iter()) {
                    *value = u32::from(palette[usize::from(id)].id());
                }
            }
            Blocks::Wide(states) => {
                for (value, state) in out.iter_mut().zip(states.iter()) {
                    *value = u32::from(state.id());
                }
            }
            Blocks::Stored(stored, section) => {
                for (index, value) in out.iter_mut().enumerate() {
                    *value = u32::from(stored.block_state(*section, index).id());
                }
            }
        }
    }

    pub fn palette(&self) -> SectionPalette<'_> {
        match &self.blocks {
            Blocks::Air => SectionPalette::Air,
            Blocks::Stored(..) => SectionPalette::Stored,
            Blocks::Narrow { palette, ids, bits, .. } => SectionPalette::Narrow { palette, ids, bits: *bits },
            Blocks::Wide(states) => SectionPalette::Wide(states),
        }
    }

    #[inline]
    pub fn has_only_air(&self) -> bool {
        self.non_empty == 0
    }

    #[inline(always)]
    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) -> BlockState {
        let previous = self.blocks.replace(block_index(x, y, z), state);
        self.written = true;
        self.non_empty = self.non_empty - u16::from(!previous.is_air()) + u16::from(!state.is_air());
        previous
    }

    pub(crate) fn place_ore_span(
        &mut self,
        lx: i32,
        lz: i32,
        ly_lo: i32,
        ly_hi: i32,
        skip_air: bool,
        mut match_state: impl FnMut(BlockState) -> Option<BlockState>,
    ) -> u32 {
        let base_xz = (((lz & 15) << 4) | (lx & 15)) as usize;
        self.blocks.unpack();
        match &mut self.blocks {
            Blocks::Stored(..) => 0,
            Blocks::Air => {
                if skip_air {
                    return 0;
                }
                let Some(replacement) = match_state(BlockState::AIR) else {
                    return 0;
                };
                self.set_column_run(lx, lz, ly_lo, ly_hi, replacement);
                (ly_hi - ly_lo + 1) as u32
            }
            Blocks::Narrow { palette, ids, last, bits } => {
                let mut placed = 0u32;
                let mut delta: i32 = 0;
                let mut idx = ((ly_lo as usize) << 8) | base_xz;
                let mut miss_id: Option<u8> = None;
                let mut hit_prev_id: Option<u8> = None;
                let mut hit_rep_id: u8 = 0;
                let mut hit_air_delta: i32 = 0;
                let mut resume_ly: Option<i32> = None;
                for ly in ly_lo..=ly_hi {
                    let prev_id = ids[idx];
                    if miss_id == Some(prev_id) {
                        idx += 256;
                        continue;
                    }
                    if hit_prev_id == Some(prev_id) {
                        ids[idx] = hit_rep_id;
                        delta += hit_air_delta;
                        placed += 1;
                        idx += 256;
                        continue;
                    }
                    let state = palette[usize::from(prev_id)];
                    let Some(replacement) = match_state(state) else {
                        miss_id = Some(prev_id);
                        idx += 256;
                        continue;
                    };
                    let rep_id = if palette[usize::from(*last)] == replacement {
                        Some(*last)
                    } else if let Some(found) = palette.iter().position(|&known| known == replacement) {
                        Some(found as u8)
                    } else if palette.len() < 1 << *bits {
                        palette.push(replacement);
                        Some((palette.len() - 1) as u8)
                    } else {
                        None
                    };
                    let Some(rep_id) = rep_id else {
                        resume_ly = Some(ly);
                        break;
                    };
                    *last = rep_id;
                    let air_delta = i32::from(!replacement.is_air()) - i32::from(!state.is_air());
                    hit_prev_id = Some(prev_id);
                    hit_rep_id = rep_id;
                    hit_air_delta = air_delta;
                    ids[idx] = rep_id;
                    delta += air_delta;
                    placed += 1;
                    idx += 256;
                }
                if placed > 0 {
                    self.written = true;
                    self.non_empty = (i32::from(self.non_empty) + delta) as u16;
                }
                if let Some(ly) = resume_ly {
                    self.blocks.grow();
                    placed += self.place_ore_span(lx, lz, ly, ly_hi, skip_air, match_state);
                }
                placed
            }
            Blocks::Wide(states) => {
                let mut placed = 0u32;
                let mut delta: i32 = 0;
                let mut idx = ((ly_lo as usize) << 8) | base_xz;
                for _ in ly_lo..=ly_hi {
                    let state = states[idx];
                    if let Some(replacement) = match_state(state) {
                        states[idx] = replacement;
                        delta += i32::from(!replacement.is_air()) - i32::from(!state.is_air());
                        placed += 1;
                    }
                    idx += 256;
                }
                if placed > 0 {
                    self.written = true;
                    self.non_empty = (i32::from(self.non_empty) + delta) as u16;
                }
                placed
            }
        }
    }

    fn set_column_run(&mut self, lx: i32, lz: i32, ly_low: i32, ly_high: i32, state: BlockState) {
        self.written = true;
        let state_non_air = !state.is_air();
        let count = (ly_high - ly_low + 1) as u16;
        let base_xz = (((lz & 15) << 4) | (lx & 15)) as usize;
        self.blocks.unpack();
        match &mut self.blocks {
            Blocks::Stored(..) => {}
            Blocks::Air if state == BlockState::AIR => {}
            Blocks::Air => {
                let mut ids = Box::new([0u8; SECTION_BLOCKS]);
                let mut idx = ((ly_low as usize) << 8) | base_xz;
                for _ in ly_low..=ly_high {
                    ids[idx] = 1;
                    idx += 256;
                }
                let mut palette = Vec::with_capacity(1 << LINEAR_BITS);
                palette.push(BlockState::AIR);
                palette.push(state);
                self.blocks = Blocks::Narrow { palette, ids, last: 1, bits: LINEAR_BITS };
                if state_non_air {
                    self.non_empty += count;
                }
            }
            Blocks::Narrow { palette, ids, last, bits } => {
                let id = if palette[usize::from(*last)] == state {
                    Some(*last)
                } else if let Some(found) = palette.iter().position(|&known| known == state) {
                    Some(found as u8)
                } else if palette.len() < 1 << *bits {
                    palette.push(state);
                    Some((palette.len() - 1) as u8)
                } else {
                    None
                };
                if let Some(id) = id {
                    *last = id;
                    let air_at_0 = palette[0] == BlockState::AIR;
                    let mut idx = ((ly_low as usize) << 8) | base_xz;
                    let mut delta: i32 = 0;
                    let new_bit = i32::from(state_non_air);
                    for _ in ly_low..=ly_high {
                        let prev_id = ids[idx];
                        let prev_non_air = if air_at_0 && prev_id == 0 {
                            0
                        } else {
                            i32::from(!palette[usize::from(prev_id)].is_air())
                        };
                        ids[idx] = id;
                        delta += new_bit - prev_non_air;
                        idx += 256;
                    }
                    self.non_empty = (i32::from(self.non_empty) + delta) as u16;
                } else {
                    self.blocks.grow();
                    self.set_column_run(lx, lz, ly_low, ly_high, state);
                }
            }
            Blocks::Wide(states) => {
                let mut idx = ((ly_low as usize) << 8) | base_xz;
                let mut delta: i32 = 0;
                let new_bit = i32::from(state_non_air);
                for _ in ly_low..=ly_high {
                    let prev = std::mem::replace(&mut states[idx], state);
                    delta += new_bit - i32::from(!prev.is_air());
                    idx += 256;
                }
                self.non_empty = (i32::from(self.non_empty) + delta) as u16;
            }
        }
    }

    pub fn biomes(&self) -> &BlockBiomes {
        self.biomes.get()
    }

    pub fn written(&self) -> bool {
        self.written
    }
}

#[derive(Clone)]
pub struct ChunkBiomes {
    x: i32,
    z: i32,
    min_y: i32,
    pub(crate) sections: Vec<[Biome; SECTION_BIOMES]>,
}

impl ChunkBiomes {
    pub fn new(x: i32, z: i32, min_y: i32, height: i32) -> ChunkBiomes {
        let count = (height / SECTION_SIZE) as usize;
        ChunkBiomes { x, z, min_y, sections: vec![[biome(DEFAULT_BIOME); SECTION_BIOMES]; count] }
    }

    pub fn x(&self) -> i32 {
        self.x
    }

    pub fn z(&self) -> i32 {
        self.z
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn height(&self) -> i32 {
        self.sections.len() as i32 * SECTION_SIZE
    }

    pub fn set(&mut self, section: usize, x: i32, y: i32, z: i32, biome: Biome) {
        self.sections[section][biome_index(x, y, z)] = biome;
    }

    pub fn section(&self, section: usize) -> &[Biome; SECTION_BIOMES] {
        &self.sections[section]
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn noise_biome(&self, [x, y, z]: [i32; 3]) -> Biome {
        let quart_y = (y - (self.min_y >> 2)).clamp(0, self.sections.len() as i32 * SECTION_QUARTS - 1);
        self.sections[(quart_y >> 2) as usize][biome_index(x, quart_y, z)]
    }
}

#[inline(always)]
pub(crate) fn block_index(x: i32, y: i32, z: i32) -> usize {
    (((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize
}

fn biome_index(x: i32, y: i32, z: i32) -> usize {
    (((y & 3) << 4) | ((z & 3) << 2) | (x & 3)) as usize
}

pub struct ProtoChunk {
    x: i32,
    z: i32,
    min_y: i32,
    height: i32,
    sections: Vec<Section>,
    heightmaps: [Box<[u16; COLUMNS]>; HEIGHTMAPS],
    primed: [bool; HEIGHTMAPS],
    post_processing: Vec<Vec<u16>>,
    status: ChunkStatus,
    block_entities: BTreeMap<[i32; 3], BlockEntity>,
    created_block_entities: Vec<[i32; 3]>,
    block_ticks: Ticks,
    fluid_ticks: Ticks,
    entities: Vec<ChunkEntity>,
    poi_changes: Vec<PoiChange>,
    pub(crate) retrogen: Option<Retrogen>,
    pub(crate) old_area: Option<OldArea>,
    noise_biomes: Option<ChunkBiomes>,
    biomes_filled: bool,
}

pub type PoiChange = ([i32; 3], BlockState, BlockState);

#[derive(Clone, Debug, PartialEq)]
pub struct ChunkEntity {
    pub kind: &'static str,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub data: Compound,
}

impl ChunkEntity {
    pub fn tag(&self) -> Compound {
        let mut tag = Compound::new();
        tag.insert("id".to_owned(), Tag::String(self.kind.to_owned()));
        tag.insert("Pos".to_owned(), Tag::List(self.position.iter().map(|&value| Tag::Double(value)).collect()));
        tag.insert("Rotation".to_owned(), Tag::List(self.rotation.iter().map(|&value| Tag::Float(value)).collect()));
        tag.merge(&self.data);
        tag
    }
}

impl ProtoChunk {
    pub fn new(x: i32, z: i32, min_y: i32, height: i32) -> ProtoChunk {
        assert!(
            min_y % SECTION_SIZE == 0 && height % SECTION_SIZE == 0 && height > 0,
            "a chunk spans whole sections"
        );
        let count = (height / SECTION_SIZE) as usize;
        let plains = biome(DEFAULT_BIOME);
        let sections = (0..count)
            .map(|_| Section {
                blocks: Blocks::Air,
                biomes: SectionBiomes::Own(BlockBiomes::uniform(plains)),
                non_empty: 0,
                written: false,
            })
            .collect();
        ProtoChunk {
            x,
            z,
            min_y,
            height,
            sections,
            heightmaps: std::array::from_fn(|_| Box::new([0; COLUMNS])),
            primed: [false; HEIGHTMAPS],
            post_processing: vec![Vec::new(); count],
            status: ChunkStatus::Empty,
            block_entities: BTreeMap::new(),
            created_block_entities: Vec::new(),
            entities: Vec::new(),
            poi_changes: Vec::new(),
            block_ticks: Ticks::default(),
            fluid_ticks: Ticks::default(),
            retrogen: None,
            old_area: None,
            noise_biomes: None,
            biomes_filled: false,
        }
    }

    pub fn block_ticks(&self) -> &Ticks {
        &self.block_ticks
    }

    pub fn block_ticks_mut(&mut self) -> &mut Ticks {
        &mut self.block_ticks
    }

    pub fn fluid_ticks(&self) -> &Ticks {
        &self.fluid_ticks
    }

    pub fn fluid_ticks_mut(&mut self) -> &mut Ticks {
        &mut self.fluid_ticks
    }

    pub fn status(&self) -> ChunkStatus {
        self.status
    }

    pub fn set_status(&mut self, status: ChunkStatus) {
        self.status = status;
    }

    pub fn entities(&self) -> &[ChunkEntity] {
        &self.entities
    }

    pub fn add_entity(&mut self, entity: ChunkEntity) {
        self.entities.push(entity);
    }

    pub fn take_entities(&mut self) -> Vec<ChunkEntity> {
        std::mem::take(&mut self.entities)
    }

    pub fn note_poi_change(&mut self, change: PoiChange) {
        self.poi_changes.push(change);
    }

    pub fn take_poi_changes(&mut self) -> Vec<PoiChange> {
        std::mem::take(&mut self.poi_changes)
    }

    pub fn block_entities(&self) -> &BTreeMap<[i32; 3], BlockEntity> {
        &self.block_entities
    }

    pub fn block_entity(&self, position: [i32; 3]) -> Option<&BlockEntity> {
        self.block_entities.get(&position)
    }

    pub fn block_entity_mut(&mut self, position: [i32; 3]) -> Option<&mut BlockEntity> {
        self.block_entities.get_mut(&position)
    }

    pub fn set_block_entity(&mut self, position: [i32; 3], entity: BlockEntity) {
        let created = !matches!(entity, BlockEntity::Pending | BlockEntity::Loaded { .. });
        self.block_entities.insert(position, entity);
        if created {
            self.note_created_block_entity(position);
        }
    }

    pub fn remove_block_entity(&mut self, position: [i32; 3]) {
        self.block_entities.remove(&position);
        self.created_block_entities.retain(|created| *created != position);
    }

    pub fn note_created_block_entity(&mut self, position: [i32; 3]) {
        if !self.created_block_entities.contains(&position) {
            self.created_block_entities.push(position);
        }
    }

    pub fn created_block_entities(&self) -> &[[i32; 3]] {
        &self.created_block_entities
    }

    pub fn set_created_block_entities(&mut self, positions: Vec<[i32; 3]>) {
        self.created_block_entities = positions;
    }

    pub fn x(&self) -> i32 {
        self.x
    }

    pub fn z(&self) -> i32 {
        self.z
    }

    pub fn min_block_x(&self) -> i32 {
        self.x.wrapping_shl(4)
    }

    pub fn min_block_z(&self) -> i32 {
        self.z.wrapping_shl(4)
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn section_y(&self, section: usize) -> i32 {
        (self.min_y >> 4) + section as i32
    }

    #[inline]
    pub fn section(&self, section: usize) -> &Section {
        &self.sections[section]
    }

    #[inline]
    pub(crate) fn section_mut(&mut self, section: usize) -> &mut Section {
        &mut self.sections[section]
    }

    #[inline(always)]
    pub(crate) fn section_index(&self, y: i32) -> usize {
        ((y >> 4) - (self.min_y >> 4)) as usize
    }

    #[inline(always)]
    fn is_inside_build_height(&self, y: i32) -> bool {
        ((y - self.min_y) as u32) < (self.height as u32)
    }

    #[inline]
    pub fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        if !self.is_inside_build_height(y) {
            return void_air();
        }
        self.block_state_in_bounds(x, y, z)
    }

    #[inline(always)]
    pub(crate) fn block_state_in_bounds(&self, x: i32, y: i32, z: i32) -> BlockState {
        let section = &self.sections[self.section_index(y)];
        if section.has_only_air() {
            return BlockState::AIR;
        }
        section.block_state(x, y, z)
    }

    pub fn load_stored(&mut self, stored: &Arc<dyn StoredSections>, section: usize, empty: bool, non_air: u16) {
        self.sections[section] = Section {
            blocks: if empty { Blocks::Air } else { Blocks::Stored(Arc::clone(stored), section) },
            biomes: SectionBiomes::Stored(Arc::clone(stored), section, OnceLock::new()),
            non_empty: non_air,
            written: false,
        };
    }

    #[inline]
    pub fn set_block_state(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        let section = self.section_index(y);
        self.sections[section].set(x, y, z, state);
    }

    pub(crate) fn set_column_run(&mut self, x: i32, z: i32, y_low: i32, y_high: i32, state: BlockState) {
        let min_sec = self.min_y >> 4;
        let lx = x & 15;
        let lz = z & 15;
        let mut y = y_low;
        while y <= y_high {
            let sec_y = y >> 4;
            let ly_low = y & 15;
            let sec_top = (sec_y << 4) + 15;
            let end_y = y_high.min(sec_top);
            let ly_high = end_y & 15;
            self.sections[(sec_y - min_sec) as usize].set_column_run(lx, lz, ly_low, ly_high, state);
            y = end_y + 1;
        }
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: BlockState) -> BlockState {
        if !self.is_inside_build_height(y) {
            return void_air();
        }
        let section = self.section_index(y);
        if self.sections[section].has_only_air() && state == BlockState::AIR {
            return state;
        }
        let previous = self.sections[section].set(x, y, z, state);
        let mut missing = [HeightmapKind::WorldSurface; HEIGHTMAPS];
        let mut count = 0;
        for &kind in self.status.heightmaps_after() {
            if self.primed[kind as usize] {
                self.update_heightmap(kind, x & 15, y, z & 15, state);
            } else {
                missing[count] = kind;
                count += 1;
            }
        }
        if count > 0 {
            self.prime_heightmaps(&missing[..count]);
        }
        previous
    }

    pub fn has_heightmap(&self, kind: HeightmapKind) -> bool {
        self.primed[kind as usize]
    }

    pub fn prime_heightmaps(&mut self, kinds: &[HeightmapKind]) {
        for &kind in kinds {
            self.primed[kind as usize] = true;
        }
        let top_section = match self.highest_filled_section() {
            Some(section) => section,
            None => return,
        };
        let (motion, no_leaves) = heightmap_tags();
        let mut remaining = [HeightmapKind::WorldSurface; HEIGHTMAPS];
        let count = kinds.len();
        for z in 0..16 {
            for x in 0..16 {
                remaining[..count].copy_from_slice(kinds);
                let mut left = count;
                'column: for section_idx in (0..=top_section).rev() {
                    let section = &self.sections[section_idx];
                    if section.has_only_air() {
                        continue;
                    }
                    let base_y = self.min_y + (section_idx as i32) * SECTION_SIZE;
                    for local_y in (0..16).rev() {
                        let state = section.block_state(x, local_y, z);
                        if state == BlockState::AIR {
                            continue;
                        }
                        let y = base_y + local_y;
                        let mut index = 0;
                        while index < left {
                            let kind = remaining[index];
                            if kind.is_opaque_with(state, motion, no_leaves) {
                                self.heightmaps[kind as usize][column(x, z)] = (y + 1 - self.min_y) as u16;
                                left -= 1;
                                remaining[index] = remaining[left];
                            } else {
                                index += 1;
                            }
                        }
                        if left == 0 {
                            break 'column;
                        }
                    }
                }
            }
        }
    }

    pub fn copy_heightmap(&mut self, from: HeightmapKind, to: HeightmapKind) {
        self.heightmaps[to as usize] = self.heightmaps[from as usize].clone();
        self.primed[from as usize] = true;
        self.primed[to as usize] = true;
    }

    pub fn height_at(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        self.first_available(kind, x, z) - 1
    }

    pub fn highest_filled_section(&self) -> Option<usize> {
        self.sections.iter().rposition(|section| !section.has_only_air())
    }

    pub fn biome(&self, x: i32, y: i32, z: i32) -> Biome {
        let y = y.clamp(self.min_y, self.max_y());
        self.sections[self.section_index(y)].biomes().get(x, y, z)
    }

    pub fn biome_view(&self) -> ChunkBiomeView {
        ChunkBiomeView { min_y: self.min_y, sections: self.sections.iter().map(|section| section.biomes().clone()).collect() }
    }

    pub fn add_possible_biomes(&self, mask: &mut BiomeMask) {
        for section in &self.sections {
            section.biomes.visit(&mut |biome| mask.insert(biome));
        }
    }

    pub fn load_section_biomes(&mut self, section: usize, biomes: BlockBiomes) {
        self.sections[section].biomes = SectionBiomes::Own(biomes);
    }

    pub fn fill_biomes(&mut self, mut fill: impl FnMut([i32; 3], &BlockBiomes) -> BlockBiomes) {
        for index in 0..self.sections.len() {
            let min = [self.min_block_x(), self.section_y(index) << 4, self.min_block_z()];
            self.sections[index].biomes = SectionBiomes::Own(fill(min, self.sections[index].biomes()));
        }
        self.biomes_filled = true;
    }

    pub fn biomes_filled(&self) -> bool {
        self.biomes_filled
    }

    pub fn noise_biomes(&self) -> Option<&ChunkBiomes> {
        self.noise_biomes.as_ref()
    }

    pub fn noise_biomes_mut(&mut self) -> &mut ChunkBiomes {
        let (x, z, min_y, height) = (self.x, self.z, self.min_y, self.height);
        self.noise_biomes.get_or_insert_with(|| ChunkBiomes::new(x, z, min_y, height))
    }

    pub fn set_noise_biomes(&mut self, noise_biomes: Option<ChunkBiomes>) {
        self.noise_biomes = noise_biomes;
    }

    pub fn first_available(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        i32::from(self.heightmaps[kind as usize][column(x, z)]) + self.min_y
    }

    pub fn set_height(&mut self, kind: HeightmapKind, x: i32, z: i32, height: i32) {
        self.heightmaps[kind as usize][column(x, z)] = (height - self.min_y) as u16;
        self.primed[kind as usize] = true;
    }

    pub fn update_heightmap(&mut self, kind: HeightmapKind, x: i32, y: i32, z: i32, state: BlockState) -> bool {
        let first_available = self.first_available(kind, x, z);
        if y <= first_available - 2 {
            return false;
        }
        if kind.is_opaque(state) {
            if y >= first_available {
                self.set_height(kind, x, z, y + 1);
                return true;
            }
        } else if first_available - 1 == y {
            for below in (self.min_y..y).rev() {
                if kind.is_opaque(self.block_state(x, below, z)) {
                    self.set_height(kind, x, z, below + 1);
                    return true;
                }
            }
            self.set_height(kind, x, z, self.min_y);
            return true;
        }
        false
    }

    pub fn mark_for_post_processing(&mut self, x: i32, y: i32, z: i32) {
        if self.is_inside_build_height(y) {
            let section = self.section_index(y);
            let packed = ((x & 15) | ((y & 15) << 4) | ((z & 15) << 8)) as u16;
            self.post_processing[section].push(packed);
        }
    }

    pub fn post_processing(&self, section: usize) -> &[u16] {
        &self.post_processing[section]
    }
}

fn void_air() -> BlockState {
    static STATE: OnceLock<BlockState> = OnceLock::new();
    *STATE.get_or_init(|| {
        Block::from_name(VOID_AIR)
            .expect("void air is a block")
            .default_state()
    })
}

fn column(x: i32, z: i32) -> usize {
    (x + z * 16) as usize
}
