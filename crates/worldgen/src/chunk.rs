use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};

use crate::biome::{Biome, biome};
use crate::biome_manager::BiomeMask;
use crate::block_entity::BlockEntity;
use crate::blending::OldArea;
use crate::retrogen::Retrogen;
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

    pub fn is_opaque(self, state: BlockState) -> bool {
        static MOTION: OnceLock<BlockTag> = OnceLock::new();
        static NO_LEAVES: OnceLock<BlockTag> = OnceLock::new();
        let motion = || MOTION.get_or_init(|| BlockTag::load(MOTION_BLOCKING_TAG)).contains(state.block());
        match self {
            HeightmapKind::WorldSurfaceWg | HeightmapKind::WorldSurface => !state.is_air(),
            HeightmapKind::OceanFloorWg | HeightmapKind::OceanFloor => motion(),
            HeightmapKind::MotionBlocking => motion() || state.has_fluid(),
            HeightmapKind::MotionBlockingNoLeaves => {
                NO_LEAVES.get_or_init(|| BlockTag::load(NO_LEAVES_TAG)).contains(state.block()) || state.has_fluid()
            }
        }
    }
}

const LINEAR_BITS: u8 = 4;
pub const NARROW_BITS: u8 = 8;

enum Blocks {
    Air,
    Narrow { palette: Vec<BlockState>, ids: Box<[u8; SECTION_BLOCKS]>, last: u8, bits: u8 },
    Wide(Box<[BlockState; SECTION_BLOCKS]>),
}

fn non_air_count(palette: &[BlockState], ids: &[u8; SECTION_BLOCKS]) -> u16 {
    let highest = ids.iter().copied().max().unwrap_or(0);
    assert!(usize::from(highest) < palette.len(), "every block id is in the palette");
    let mut air = palette.iter().enumerate().filter(|(_, state)| state.is_air()).map(|(id, _)| id as u8);
    let air_blocks = match (air.next(), air.next()) {
        (None, _) => 0,
        (Some(only), None) => ids.iter().filter(|&&id| id == only).count(),
        _ => ids.iter().filter(|&&id| palette[usize::from(id)].is_air()).count(),
    };
    (SECTION_BLOCKS - air_blocks) as u16
}

pub enum SectionPalette<'a> {
    Air,
    Narrow { palette: &'a [BlockState], ids: &'a [u8; SECTION_BLOCKS], bits: u8 },
    Wide(&'a [BlockState; SECTION_BLOCKS]),
}

impl Blocks {
    fn get(&self, index: usize) -> BlockState {
        match self {
            Blocks::Air => BlockState::AIR,
            Blocks::Narrow { palette, ids, .. } => palette[usize::from(ids[index])],
            Blocks::Wide(states) => states[index],
        }
    }

    fn replace(&mut self, index: usize, state: BlockState) -> BlockState {
        match self {
            Blocks::Air if state == BlockState::AIR => BlockState::AIR,
            Blocks::Air => {
                *self = Blocks::Narrow { palette: vec![BlockState::AIR], ids: Box::new([0; SECTION_BLOCKS]), last: 0, bits: 0 };
                self.replace(index, state)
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
        }
    }

    fn grow(&mut self) {
        let Blocks::Narrow { palette, ids, bits, .. } = self else {
            return;
        };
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
        *self = Blocks::Narrow { palette: rebuilt, ids: std::mem::replace(ids, Box::new([0; SECTION_BLOCKS])), last: 0, bits: grown };
    }
}

#[derive(Clone)]
pub struct BlockBiomes {
    palette: Vec<Biome>,
    bits: u8,
    biomes: Option<Arc<[Biome; SECTION_BLOCKS]>>,
}

impl BlockBiomes {
    pub fn uniform(biome: Biome) -> BlockBiomes {
        BlockBiomes { palette: vec![biome], bits: 0, biomes: None }
    }

    pub fn sized(initial: Biome, bits: u8) -> BlockBiomes {
        BlockBiomes { palette: vec![initial], bits, biomes: (bits > 0).then(|| Arc::new([initial; SECTION_BLOCKS])) }
    }

    pub fn loaded(palette: Vec<Biome>, bits: u8, biome: impl Fn(usize) -> Biome) -> BlockBiomes {
        BlockBiomes { palette, bits, biomes: (bits > 0).then(|| Arc::new(std::array::from_fn(biome))) }
    }

    pub fn palette(&self) -> &[Biome] {
        &self.palette
    }

    pub fn bits(&self) -> u8 {
        self.bits
    }

    pub fn at(&self, index: usize) -> Biome {
        self.biomes.as_ref().map_or(self.palette[0], |biomes| biomes[index])
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Biome {
        self.at(block_index(x, y, z))
    }

    fn register(&mut self, biome: Biome) {
        if !self.palette.contains(&biome) {
            assert!(self.palette.len() < 1 << self.bits, "a sized biome section holds every biome it is given");
            self.palette.push(biome);
        }
    }

    pub(crate) fn set(&mut self, x: i32, y: i32, z: i32, biome: Biome) {
        self.register(biome);
        if let Some(biomes) = &mut self.biomes {
            Arc::make_mut(biomes)[block_index(x, y, z)] = biome;
        }
    }

    pub(crate) fn fill(&mut self, from: [i32; 3], to: [i32; 3], biome: Biome) {
        self.register(biome);
        let Some(biomes) = &mut self.biomes else {
            return;
        };
        let biomes = Arc::make_mut(biomes);
        for z in from[2]..=to[2] {
            for y in from[1]..=to[1] {
                for x in from[0]..=to[0] {
                    biomes[block_index(x, y, z)] = biome;
                }
            }
        }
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
}

pub struct Section {
    blocks: Blocks,
    biomes: BlockBiomes,
    non_empty: u16,
    written: bool,
}

impl Section {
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
        }
    }

    pub fn palette(&self) -> SectionPalette<'_> {
        match &self.blocks {
            Blocks::Air => SectionPalette::Air,
            Blocks::Narrow { palette, ids, bits, .. } => SectionPalette::Narrow { palette, ids, bits: *bits },
            Blocks::Wide(states) => SectionPalette::Wide(states),
        }
    }

    pub fn has_only_air(&self) -> bool {
        self.non_empty == 0
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) -> BlockState {
        let previous = self.blocks.replace(block_index(x, y, z), state);
        self.written = true;
        self.non_empty = self.non_empty - u16::from(!previous.is_air()) + u16::from(!state.is_air());
        previous
    }

    pub fn biomes(&self) -> &BlockBiomes {
        &self.biomes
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

fn block_index(x: i32, y: i32, z: i32) -> usize {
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
    post_processing: Vec<Vec<u16>>,
    status: ChunkStatus,
    block_entities: BTreeMap<[i32; 3], BlockEntity>,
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
                biomes: BlockBiomes::uniform(plains),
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
            post_processing: vec![Vec::new(); count],
            status: ChunkStatus::Empty,
            block_entities: BTreeMap::new(),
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

    pub fn block_entity_mut(&mut self, position: [i32; 3]) -> Option<&mut BlockEntity> {
        self.block_entities.get_mut(&position)
    }

    pub fn set_block_entity(&mut self, position: [i32; 3], entity: BlockEntity) {
        self.block_entities.insert(position, entity);
    }

    pub fn remove_block_entity(&mut self, position: [i32; 3]) {
        self.block_entities.remove(&position);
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

    pub fn section(&self, section: usize) -> &Section {
        &self.sections[section]
    }

    fn section_index(&self, y: i32) -> usize {
        ((y >> 4) - (self.min_y >> 4)) as usize
    }

    fn is_inside_build_height(&self, y: i32) -> bool {
        y >= self.min_y && y <= self.max_y()
    }

    pub fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        if !self.is_inside_build_height(y) {
            return void_air();
        }
        let section = &self.sections[self.section_index(y)];
        if section.has_only_air() {
            return BlockState::AIR;
        }
        section.block_state(x, y, z)
    }

    pub fn load_section_blocks(&mut self, section: usize, palette: Vec<BlockState>, bits: u8, id: impl Fn(usize) -> u32) {
        let blocks = if bits > NARROW_BITS {
            Blocks::Wide(Box::new(std::array::from_fn(|index| BlockState::from_id(id(index) as u16).unwrap_or(BlockState::AIR))))
        } else if palette.is_empty() || palette == [BlockState::AIR] {
            Blocks::Air
        } else {
            Blocks::Narrow { palette, ids: Box::new(std::array::from_fn(|index| id(index) as u8)), last: 0, bits }
        };
        let non_empty = (0..SECTION_BLOCKS).filter(|&index| !blocks.get(index).is_air()).count() as u16;
        let target = &mut self.sections[section];
        target.blocks = blocks;
        target.non_empty = non_empty;
        target.written = false;
    }

    pub fn load_section_ids(&mut self, section: usize, palette: Vec<BlockState>, bits: u8, ids: Box<[u8; SECTION_BLOCKS]>) {
        let blocks = if palette.is_empty() || palette == [BlockState::AIR] {
            Blocks::Air
        } else {
            Blocks::Narrow { palette, ids, last: 0, bits }
        };
        let non_empty = match &blocks {
            Blocks::Narrow { palette, ids, .. } => non_air_count(palette, ids),
            _ => 0,
        };
        let target = &mut self.sections[section];
        target.blocks = blocks;
        target.non_empty = non_empty;
        target.written = false;
    }

    pub fn set_block_state(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        let section = self.section_index(y);
        self.sections[section].set(x, y, z, state);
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
        for &kind in self.status.heightmaps_after() {
            self.update_heightmap(kind, x & 15, y, z & 15, state);
        }
        previous
    }

    pub fn prime_heightmaps(&mut self, kinds: &[HeightmapKind]) {
        let top = match self.highest_filled_section() {
            Some(section) => self.section_y(section) * SECTION_SIZE + SECTION_SIZE,
            None => self.min_y + SECTION_SIZE,
        };
        let mut remaining = Vec::with_capacity(kinds.len());
        for x in 0..16 {
            for z in 0..16 {
                remaining.clear();
                remaining.extend_from_slice(kinds);
                for y in (self.min_y..top).rev() {
                    let state = self.block_state(x, y, z);
                    if state == BlockState::AIR {
                        continue;
                    }
                    let mut index = 0;
                    while index < remaining.len() {
                        if remaining[index].is_opaque(state) {
                            self.set_height(remaining[index], x, z, y + 1);
                            remaining.remove(index);
                        } else {
                            index += 1;
                        }
                    }
                    if remaining.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    pub fn copy_heightmap(&mut self, from: HeightmapKind, to: HeightmapKind) {
        self.heightmaps[to as usize] = self.heightmaps[from as usize].clone();
    }

    pub fn height_at(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        self.first_available(kind, x, z) - 1
    }

    pub fn highest_filled_section(&self) -> Option<usize> {
        self.sections.iter().rposition(|section| !section.has_only_air())
    }

    pub fn biome(&self, x: i32, y: i32, z: i32) -> Biome {
        let y = y.clamp(self.min_y, self.max_y());
        self.sections[self.section_index(y)].biomes.get(x, y, z)
    }

    pub fn biome_view(&self) -> ChunkBiomeView {
        ChunkBiomeView { min_y: self.min_y, sections: self.sections.iter().map(|section| section.biomes.clone()).collect() }
    }

    pub fn add_possible_biomes(&self, mask: &mut BiomeMask) {
        for section in &self.sections {
            for &biome in section.biomes.palette() {
                mask.insert(biome);
            }
        }
    }

    pub fn load_section_biomes(&mut self, section: usize, biomes: BlockBiomes) {
        self.sections[section].biomes = biomes;
    }

    pub fn fill_biomes(&mut self, mut fill: impl FnMut([i32; 3], &BlockBiomes) -> BlockBiomes) {
        for index in 0..self.sections.len() {
            let min = [self.min_block_x(), self.section_y(index) << 4, self.min_block_z()];
            self.sections[index].biomes = fill(min, &self.sections[index].biomes);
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
