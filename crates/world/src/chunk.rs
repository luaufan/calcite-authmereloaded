use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use calcite_data::{Block, BlockState, DimensionType, InsideRule};
use calcite_nbt::{Compound, Tag};
use calcite_rows::{NIBBLE_BYTES, Nibbles};

use crate::container::{Container, Kind, ceil_log2, palette_entries};
use crate::height_packing::HeightPacking;
use crate::ticking_ids::TickingIds;
use crate::upgrade_data::UpgradeData;

const FULL: &str = "minecraft:full";
pub const STATUS: &str = "status";
pub const WORLDGEN_HEIGHTMAP_KEYS: [&str; 2] = ["OCEAN_FLOOR_WG", "WORLD_SURFACE_WG"];
const PLAINS: &str = "minecraft:plains";
const BIOMES: &str = "minecraft:worldgen/biome";
pub const NOISE_BIOMES: &str = "noise_biomes";
static COMPARATOR: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:comparator").expect("comparators are vanilla blocks"));

#[derive(Clone)]
pub struct Section {
    pub blocks: Container,
    pub biomes: Container,
    pub non_air: u16,
    pub fluids: u16,
    pub ticking_blocks: u16,
    pub ticking_fluids: u16,
    pub odd_shapes: u16,
    pub inside_effects: u16,
    pub comparators: u16,
    pub(crate) ticking_ids: TickingIds,
}

impl Section {
    pub(crate) fn new(blocks: Container, biomes: Container) -> Section {
        let mut section = Section { blocks: Container::single(0), biomes, non_air: 0, fluids: 0, ticking_blocks: 0, ticking_fluids: 0, odd_shapes: 0, inside_effects: 0, comparators: 0, ticking_ids: TickingIds::default() };
        section.replace_blocks(blocks);
        section
    }

    pub fn replace_blocks(&mut self, blocks: Container) {
        [self.non_air, self.fluids, self.ticking_blocks, self.ticking_fluids, self.odd_shapes, self.inside_effects, self.comparators] = blocks.counts(|id| weights(state(id)));
        self.blocks = blocks;
        self.ticking_ids = TickingIds::of(&self.blocks, self.ticking_blocks > 0);
    }

    pub fn replace_blocks_narrow(&mut self, palette: &[BlockState], ids: &[u8; 4096], bits: u8) {
        let mut hist = [0u16; 256];
        for &id in ids {
            hist[usize::from(id)] += 1;
        }
        let mut totals = [0u16; 7];
        for (index, &block) in palette.iter().enumerate() {
            let count = hist[index];
            if count != 0 {
                let w = weights(block);
                for slot in 0..7 {
                    totals[slot] += w[slot] * count;
                }
            }
        }
        [self.non_air, self.fluids, self.ticking_blocks, self.ticking_fluids, self.odd_shapes, self.inside_effects, self.comparators] = totals;
        let values: Vec<u16> = palette.iter().map(|state| state.id()).collect();
        self.blocks = Container::blocks_from_bytes(&values, bits, ids);
        self.ticking_ids = TickingIds::of_bytes(&self.blocks, palette, ids, self.ticking_blocks > 0);
    }

    pub fn has_only_air(&self) -> bool {
        self.non_air == 0
    }

    pub fn is_randomly_ticking(&self) -> bool {
        self.ticking_blocks > 0 || self.ticking_fluids > 0
    }

    pub fn ticking_cells(&self) -> u64 {
        self.ticking_ids.cells
    }

    #[inline]
    pub fn randomly_ticking_block(&self, index: usize) -> Option<BlockState> {
        if !self.ticking_ids.may_tick(self.blocks.id_at(index)) {
            return None;
        }
        Some(state(self.blocks.get(index))).filter(|state| state.is_randomly_ticking())
    }

    pub fn has_odd_shapes(&self) -> bool {
        self.odd_shapes > 0
    }

    pub fn has_inside_effects(&self) -> bool {
        self.inside_effects > 0
    }

    pub fn has_comparators(&self) -> bool {
        self.comparators > 0
    }
}

pub(crate) fn weights(state: BlockState) -> [u16; 7] {
    if state.is_air() {
        return [0; 7];
    }
    [
        1,
        u16::from(state.has_fluid()),
        u16::from(state.is_randomly_ticking()),
        u16::from(state.has_fluid() && state.is_fluid_randomly_ticking()),
        u16::from(state.has_large_collision_shape() || state.has_dynamic_shape()),
        u16::from(state.has_fluid() || state.block().inside_rule() != InsideRule::None),
        u16::from(state.block() == *COMPARATOR),
    ]
}

pub(crate) fn state(id: u32) -> BlockState {
    u16::try_from(id)
        .ok()
        .and_then(BlockState::from_id)
        .or_else(|| BlockState::from_id(0))
        .expect("state 0 exists")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightmapKind {
    WorldSurface,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

impl HeightmapKind {
    pub const ALL: [HeightmapKind; 4] = [
        HeightmapKind::WorldSurface,
        HeightmapKind::OceanFloor,
        HeightmapKind::MotionBlocking,
        HeightmapKind::MotionBlockingNoLeaves,
    ];

    pub fn key(self) -> &'static str {
        match self {
            HeightmapKind::WorldSurface => "WORLD_SURFACE",
            HeightmapKind::OceanFloor => "OCEAN_FLOOR",
            HeightmapKind::MotionBlocking => "MOTION_BLOCKING",
            HeightmapKind::MotionBlockingNoLeaves => "MOTION_BLOCKING_NO_LEAVES",
        }
    }
}

#[derive(Clone, Copy)]
pub struct PlannedTick {
    pub kind: u32,
    pub position: [i32; 3],
    pub delay: i32,
    pub priority: i32,
}

#[derive(Clone, Default)]
pub struct PlannedTicks {
    pub blocks: Vec<PlannedTick>,
    pub fluids: Vec<PlannedTick>,
}

#[derive(Clone, Default)]
pub struct Kept {
    pub inhabited_time: i64,
    pub light_correct: bool,
    pub blending_data: Option<Tag>,
    pub block_ticks: Option<Tag>,
    pub fluid_ticks: Option<Tag>,
    pub planned_ticks: Option<Box<PlannedTicks>>,
    pub post_processing: Option<Tag>,
    pub upgrade_data: Option<UpgradeData>,
    pub worldgen_heightmaps: [Option<Vec<u64>>; 2],
}

#[derive(Clone)]
struct Bare {
    sections: Arc<[Section]>,
    heights: Arc<[u64]>,
}

impl Bare {
    fn of(sections: usize) -> Bare {
        static BARE: RwLock<Vec<Bare>> = RwLock::new(Vec::new());
        let known = |kept: &[Bare]| kept.iter().find(|bare| bare.sections.len() == sections).cloned();
        let shared = known(&BARE.read().unwrap_or_else(PoisonError::into_inner));
        shared.unwrap_or_else(|| {
            let mut kept = BARE.write().unwrap_or_else(PoisonError::into_inner);
            known(&kept).unwrap_or_else(|| {
                let empty = Section::new(Container::single(0), Container::single(plains()));
                let bare = Bare { sections: vec![empty; sections].into(), heights: vec![0; HeightPacking::for_sections(sections).longs()].into() };
                kept.push(bare.clone());
                bare
            })
        })
    }
}

#[derive(Clone)]
pub struct Chunk {
    pub x: i32,
    pub z: i32,
    pub min_y: i32,
    pub sections: Arc<[Section]>,
    pub sky_light: Vec<Option<Nibbles>>,
    pub block_light: Vec<Option<Nibbles>>,
    pub heightmaps: [Arc<[u64]>; 4],
    pub block_entities: Vec<Compound>,
    pub kept: Kept,
}

impl Chunk {
    pub fn empty(x: i32, z: i32, dimension: &DimensionType) -> Chunk {
        let Bare { sections, heights } = Bare::of(dimension.section_count());
        Chunk {
            x,
            z,
            min_y: dimension.min_y,
            sections,
            sky_light: Vec::new(),
            block_light: Vec::new(),
            heightmaps: std::array::from_fn(|_| Arc::clone(&heights)),
            block_entities: Vec::new(),
            kept: Kept::default(),
        }
    }

    pub fn heightmap(&self, kind: HeightmapKind) -> &[u64] {
        &self.heightmaps[kind as usize]
    }

    pub fn height_packing(&self) -> HeightPacking {
        HeightPacking::for_sections(self.sections.len())
    }

    pub fn height(&self, kind: HeightmapKind, x: usize, z: usize) -> i32 {
        let stored = self.height_packing().get(self.heightmap(kind), x + z * 16);
        stored as i32 + self.min_y - 1
    }

    pub fn biome(&self, [x, y, z]: [i32; 3]) -> u32 {
        let y = y.clamp(self.min_y, self.min_y + self.sections.len() as i32 * 16 - 1);
        let section = &self.sections[((y - self.min_y) >> 4) as usize];
        section.biomes.get((((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize)
    }

    #[inline]
    pub fn block(&self, x: usize, y: i32, z: usize) -> BlockState {
        let section = usize::try_from((y - self.min_y) >> 4)
            .ok()
            .and_then(|index| self.sections.get(index));
        match section {
            None => state(0),
            Some(section) => {
                let index = ((((y & 15) as usize) << 4 | z) << 4) | x;
                state(section.blocks.get(index))
            }
        }
    }
}

pub enum Loaded {
    Full(Box<Chunk>),
    NotFull,
    Failed(String),
}

#[derive(Default)]
pub struct Recoverable(pub Vec<String>);

impl Recoverable {
    fn note(&mut self, (x, y, z): (i32, i32, i32), problem: &str) {
        self.0.push(format!(
            "Recoverable errors when loading section [{x}, {y}, {z}]: {problem}"
        ));
    }
}

pub fn parse_partial(
    nbt: &Compound,
    x: i32,
    z: i32,
    dimension: &DimensionType,
    recoverable: &mut Recoverable,
) -> Result<(Chunk, Option<Vec<Container>>), String> {
    parse_full(nbt, x, z, dimension, recoverable)
}

pub fn parse(
    nbt: &Compound,
    x: i32,
    z: i32,
    dimension: &DimensionType,
    recoverable: &mut Recoverable,
) -> Loaded {
    let status = nbt.string(STATUS).map(qualified);
    if status.as_deref() != Some(FULL) {
        return Loaded::NotFull;
    }
    match parse_full(nbt, x, z, dimension, recoverable) {
        Ok((chunk, _)) => Loaded::Full(Box::new(chunk)),
        Err(message) => Loaded::Failed(message),
    }
}

fn parse_full(
    nbt: &Compound,
    x: i32,
    z: i32,
    dimension: &DimensionType,
    recoverable: &mut Recoverable,
) -> Result<(Chunk, Option<Vec<Container>>), String> {
    let section_count = dimension.section_count();
    let min_section = dimension.min_section();
    let light_count = section_count + 2;
    let plains = plains();
    let block_bits = ceil_log2(BlockState::count());
    let mut sections: Vec<Option<Section>> = (0..section_count).map(|_| None).collect();
    let mut noise_biomes: Vec<Option<Container>> = vec![None; section_count];
    let mut sky_light = vec![None; light_count];
    let mut block_light = vec![None; light_count];
    for section in nbt.list("sections").unwrap_or_default() {
        let Tag::Compound(section) = section else {
            continue;
        };
        let y = i32::from(section.byte("Y").unwrap_or(0));
        if let Ok(light_index) = usize::try_from(y - (min_section - 1))
            && light_index < light_count
        {
            sky_light[light_index] = light_layer(section, "SkyLight")?;
            block_light[light_index] = light_layer(section, "BlockLight")?;
        }
        let Some(index) = usize::try_from(y - min_section)
            .ok()
            .filter(|&index| index < section_count)
        else {
            continue;
        };
        let position = (x, y, z);
        let blocks = match section.compound("block_states") {
            None => Container::single(0),
            Some(states) => {
                let (palette, data) =
                    palette_entries(states).ok_or("Missing palette for block states")?;
                let palette = palette
                    .iter()
                    .map(|entry| block_entry(entry, position, recoverable))
                    .collect();
                Container::unpack(Kind::Blocks, block_bits, palette, data)?
            }
        };
        let biomes = biome_container(section, "biomes", Kind::Biomes, position, recoverable)?.unwrap_or(Container::single(plains));
        sections[index] = Some(Section::new(blocks, biomes));
        noise_biomes[index] = biome_container(section, NOISE_BIOMES, Kind::NoiseBiomes, position, recoverable)?;
    }
    let sections = sections
        .into_iter()
        .map(|section| {
            section.unwrap_or_else(|| Section::new(Container::single(0), Container::single(plains)))
        })
        .collect();
    let stored_heightmaps = nbt.compound("Heightmaps");
    let expected_longs = HeightPacking::for_sections(dimension.section_count()).longs();
    let heightmaps = HeightmapKind::ALL.map(|kind| {
        stored_heightmaps
            .and_then(|heightmaps| heightmaps.long_array(kind.key()))
            .filter(|longs| longs.len() == expected_longs)
            .map_or_else(
                || vec![0; expected_longs].into(),
                |longs| longs.iter().map(|&long| long as u64).collect(),
            )
    });
    let block_entities = nbt
        .list("block_entities")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| match entry {
            Tag::Compound(entry) => Some(entry.clone()),
            _ => None,
        })
        .collect();
    let kept = Kept {
        inhabited_time: nbt.long("InhabitedTime").unwrap_or(0),
        light_correct: nbt.boolean("isLightOn").unwrap_or(false),
        blending_data: nbt.get("blending_data").cloned(),
        block_ticks: nbt.get("block_ticks").cloned(),
        fluid_ticks: nbt.get("fluid_ticks").cloned(),
        planned_ticks: None,
        post_processing: nbt.get("PostProcessing").cloned(),
        upgrade_data: nbt.compound("UpgradeData").map(|tag| UpgradeData::read(tag, dimension.section_count())),
        worldgen_heightmaps: WORLDGEN_HEIGHTMAP_KEYS.map(|key| {
            stored_heightmaps
                .filter(|_| nbt.string(STATUS).map(qualified).as_deref() == Some(FULL))
                .and_then(|heightmaps| heightmaps.long_array(key))
                .filter(|longs| longs.len() == expected_longs)
                .map(|longs| longs.iter().map(|&long| long as u64).collect())
        }),
    };
    let noise_biomes = noise_biomes
        .iter()
        .any(Option::is_some)
        .then(|| noise_biomes.into_iter().map(|container| container.unwrap_or(Container::single(plains))).collect());
    let chunk = Chunk { x, z, min_y: dimension.min_y, sections, sky_light, block_light, heightmaps, block_entities, kept };
    Ok((chunk, noise_biomes))
}

fn biome_container(
    section: &Compound,
    key: &str,
    kind: Kind,
    position: (i32, i32, i32),
    recoverable: &mut Recoverable,
) -> Result<Option<Container>, String> {
    let Some(states) = section.compound(key) else {
        return Ok(None);
    };
    let biomes = biome_registry();
    let plains = plains();
    let (palette, data) = palette_entries(states).ok_or("Missing palette for biomes")?;
    let palette = palette.iter().map(|entry| biome_entry(entry, biomes, plains, position, recoverable)).collect();
    Container::unpack(kind, ceil_log2(biomes.len()), palette, data).map(Some)
}

fn plains() -> u32 {
    biome_registry().iter().position(|name| *name == PLAINS).expect("plains is a biome") as u32
}

fn light_layer(section: &Compound, key: &str) -> Result<Option<Nibbles>, String> {
    match section.byte_array(key) {
        None => Ok(None),
        Some(bytes) if bytes.len() == NIBBLE_BYTES => {
            Ok(Some(Nibbles::new(&std::array::from_fn(|index| bytes[index] as u8))))
        }
        Some(bytes) => Err(format!(
            "DataLayer should be 2048 bytes not: {}",
            bytes.len()
        )),
    }
}

fn block_entry(entry: &Tag, position: (i32, i32, i32), recoverable: &mut Recoverable) -> u32 {
    let parsed = match entry {
        Tag::String(name) => Block::from_name(&qualified(name)).map(Block::default_state),
        Tag::Compound(state) => state.string("id").and_then(|id| {
            let mut result = Block::from_name(&qualified(id))?.default_state();
            for (property, value) in state
                .compound("properties")
                .into_iter()
                .flat_map(Compound::iter)
            {
                if let Tag::String(value) = value
                    && let Some(changed) = result.with_named(property, value)
                {
                    result = changed;
                }
            }
            Some(result)
        }),
        _ => None,
    };
    match parsed {
        Some(state) => u32::from(state.id()),
        None => {
            recoverable.note(position, "unknown block state");
            0
        }
    }
}

fn biome_entry(
    entry: &Tag,
    biomes: &[&str],
    plains: u32,
    position: (i32, i32, i32),
    recoverable: &mut Recoverable,
) -> u32 {
    let found = match entry {
        Tag::String(name) => {
            let name = qualified(name);
            biomes.iter().position(|biome| *biome == name)
        }
        _ => None,
    };
    match found {
        Some(id) => id as u32,
        None => {
            recoverable.note(position, "unknown biome");
            plains
        }
    }
}

fn qualified(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

pub fn biome_registry() -> &'static [&'static str] {
    calcite_data::synchronized_registries()
        .iter()
        .find(|registry| registry.name == BIOMES)
        .map(|registry| registry.entries)
        .expect("biomes are synchronized")
}
