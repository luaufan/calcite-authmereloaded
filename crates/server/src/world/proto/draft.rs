use std::sync::Arc;

use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};
use calcite_worldgen::blending::OldArea;
use calcite_worldgen::block_entity::BlockEntity;
use calcite_worldgen::ticks::{Tick, Ticks};
use calcite_worldgen::chunk::{SECTION_BIOMES, SectionPalette};
use calcite_worldgen::{Biome, BlockBiomes, ChunkBiomes, ChunkStatus as RawStatus, HeightmapKind, ProtoChunk};
use calcite_world::{Container, ContainerKind, HeightPacking, PlannedTick, PlannedTicks, biome_registry, ceil_log2};

use super::kept::{Kept, holds_only_plain_air};
use super::{Heightmap, PENDING, Proto, SavedRetrogen};
use crate::world::block_entities::{Spawner, occupant};
use crate::world::chunk_map::ChunkStatus;

const BLOCK_ENTITY_TYPES: &str = "minecraft:block_entity_type";
const FLUIDS: &str = "minecraft:fluid";

pub struct Draft {
    pub proto: Proto,
    pub raw: ProtoChunk,
}

pub(super) struct Generated {
    blocks: Ticks,
    fluids: Ticks,
    post_processing: Vec<Box<[u16]>>,
}

pub(super) fn saved_tags(generated: &Generated) -> [Tag; 3] {
    [ticks(&generated.blocks, block_name), ticks(&generated.fluids, fluid_name), saved_post_processing(generated)]
}

pub(super) fn saved_post_processing(generated: &Generated) -> Tag {
    let sections = generated
        .post_processing
        .iter()
        .map(|offsets| Tag::List(offsets.iter().map(|&offset| Tag::Short(offset as i16)).collect()))
        .collect();
    Tag::List(sections)
}

pub(super) fn planned_ticks(generated: &Generated) -> PlannedTicks {
    let planned = |ticks: &Ticks| {
        ticks
            .list()
            .iter()
            .map(|tick| PlannedTick { kind: u32::from(tick.kind), position: tick.position, delay: tick.delay, priority: tick.priority })
            .collect()
    };
    PlannedTicks { blocks: planned(&generated.blocks), fluids: planned(&generated.fluids) }
}

impl Draft {
    pub fn new(mut proto: Proto) -> Draft {
        let generated = proto.generated.take();
        let chunk = &proto.chunk;
        let height = chunk.sections.len() as i32 * 16;
        let mut raw = ProtoChunk::new(chunk.x, chunk.z, chunk.min_y, height);
        let stored = Kept::of(chunk);
        for (index, section) in chunk.sections.iter().enumerate() {
            raw.load_stored(&stored, index, holds_only_plain_air(section), section.non_air);
        }
        if let Some(noise_biomes) = &proto.noise_biomes {
            let grid = raw.noise_biomes_mut();
            for (index, container) in noise_biomes.iter().enumerate() {
                for slot in 0..SECTION_BIOMES {
                    let [x, y, z] = unpack_quart(slot);
                    grid.set(index, x, y, z, container.get(slot) as Biome);
                }
            }
        }
        for kind in Heightmap::ALL {
            if proto.present.contains(&kind) {
                let heights = unpack_heights(proto.chunk.height_packing(), proto.heightmap(kind));
                for (column, height) in heights.into_iter().enumerate() {
                    let (x, z) = ((column % 16) as i32, (column / 16) as i32);
                    raw.set_height(raw_kind(kind), x, z, chunk.min_y + height as i32);
                }
            }
        }
        let mut mark = |index: usize, offset: i32| {
            let section_y = chunk.min_y + index as i32 * 16;
            raw.mark_for_post_processing(offset & 15, section_y + (offset >> 4 & 15), offset >> 8 & 15);
        };
        match (&generated, &proto.post_processing) {
            (Some(generated), _) => {
                for (index, offsets) in generated.post_processing.iter().enumerate() {
                    for &offset in offsets.iter() {
                        mark(index, i32::from(offset as i16));
                    }
                }
            }
            (None, Some(Tag::List(sections))) => {
                for (index, offsets) in sections.iter().enumerate() {
                    let Tag::List(offsets) = offsets else {
                        continue;
                    };
                    for offset in offsets.iter().filter_map(Tag::int_value) {
                        mark(index, offset);
                    }
                }
            }
            (None, _) => {}
        }
        for entity in &chunk.block_entities {
            if let Some((position, entity)) = loaded_block_entity(entity) {
                raw.set_block_entity(position, entity);
            }
        }
        raw.set_created_block_entities(proto.created_block_entities.clone());
        match generated {
            Some(generated) => {
                *raw.block_ticks_mut() = generated.blocks;
                *raw.fluid_ticks_mut() = generated.fluids;
            }
            None => {
                load_ticks(raw.block_ticks_mut(), &chunk.kept.block_ticks, |name| Block::from_name(name).map(|block| block.id()));
                load_ticks(raw.fluid_ticks_mut(), &chunk.kept.fluid_ticks, |name| {
                    calcite_data::registry(FLUIDS).and_then(|fluids| fluids.id_of(name)).and_then(|id| u16::try_from(id).ok())
                });
            }
        }
        raw.set_status(raw_status(proto.status));
        raw.set_retrogen(proto.retrogen.as_ref().map(SavedRetrogen::raw));
        raw.set_old_area(proto.blending().as_ref().map(OldArea::of));
        Draft { proto, raw }
    }

    pub fn into_proto(self) -> Proto {
        let Draft { mut proto, raw } = self;
        let block_bits = ceil_log2(BlockState::count());
        let mut below = Container::single(0);
        for (index, section) in Arc::make_mut(&mut proto.chunk.sections).iter_mut().enumerate() {
            let source = raw.section(index);
            if raw.biomes_filled() {
                section.biomes = biome_container(source.biomes()).shared_with(&below);
                below = section.biomes.clone();
            }
            if !source.written() {
                continue;
            }
            match source.palette() {
                SectionPalette::Stored => {}
                SectionPalette::Air => section.replace_blocks(Container::single(u32::from(BlockState::AIR.id()))),
                SectionPalette::Narrow { palette, bits: 0, .. } => section.replace_blocks(Container::single(u32::from(palette[0].id()))),
                SectionPalette::Narrow { palette, ids, bits } => section.replace_blocks_narrow(palette, ids, bits),
                SectionPalette::Wide(states) => section.replace_blocks(Container::global(ContainerKind::Blocks, block_bits, |slot| u32::from(states[slot].id()))),
            }
        }
        proto.noise_biomes = raw.noise_biomes().map(noise_containers);
        if proto.status >= ChunkStatus::Terrain {
            let mut heights = [0u16; 256];
            let mut shared: Vec<Arc<[u64]>> = Vec::with_capacity(Heightmap::ALL.len());
            for kind in Heightmap::ALL {
                let raw_k = raw_kind(kind);
                if !raw.has_heightmap(raw_k) {
                    continue;
                }
                for (column, slot) in heights.iter_mut().enumerate() {
                    *slot = (raw.first_available(raw_k, (column & 15) as i32, (column >> 4) as i32) - raw.min_y()) as u16;
                }
                let packed: Arc<[u64]> = pack_heights(proto.chunk.height_packing(), &heights).into();
                *proto.heightmap_mut(kind) = shared.iter().find(|known| **known == packed).cloned().unwrap_or(packed);
                shared.push(Arc::clone(proto.shared_heightmap(kind)));
                if !proto.present.contains(&kind) {
                    proto.present.push(kind);
                }
            }
        }
        let previous: Vec<Option<[i32; 3]>> = proto.chunk.block_entities.iter().map(saved_position).collect();
        let mut entities: Vec<([i32; 3], Compound)> = raw.block_entities().iter().map(|(&position, entity)| (position, block_entity(position, entity))).collect();
        entities.sort_by_key(|(position, _)| previous.iter().position(|old| *old == Some(*position)).unwrap_or(usize::MAX));
        proto.chunk.block_entities = entities.into_iter().map(|(_, tag)| tag).collect();
        proto.created_block_entities = raw.created_block_entities().to_vec();
        proto.chunk.kept.block_ticks = None;
        proto.chunk.kept.fluid_ticks = None;
        proto.post_processing = None;
        proto.generated = Some(Box::new(Generated {
            blocks: named(raw.block_ticks(), block_name),
            fluids: named(raw.fluid_ticks(), fluid_name),
            post_processing: (0..raw.section_count()).map(|index| raw.post_processing(index).into()).collect(),
        }));
        proto
    }
}

fn biome_container(biomes: &BlockBiomes) -> Container {
    let palette = biomes.palette();
    if biomes.bits() == 0 {
        return Container::single(u32::from(palette[0]));
    }
    Container::indirect(ContainerKind::Biomes, palette, biomes.bits(), |slot| biomes.id(slot) as u32)
}

fn noise_containers(grid: &ChunkBiomes) -> Vec<Container> {
    let global_bits = ceil_log2(biome_registry().len());
    (0..grid.section_count())
        .map(|index| {
            let biomes = grid.section(index);
            let mut container = Container::single(u32::from(biomes[0]));
            for (slot, &biome) in biomes.iter().enumerate() {
                container.get_and_set(ContainerKind::NoiseBiomes, global_bits, slot, u32::from(biome));
            }
            container
        })
        .collect()
}

fn raw_status(status: ChunkStatus) -> RawStatus {
    match status {
        ChunkStatus::Empty | ChunkStatus::StructureStarts | ChunkStatus::StructureReferences | ChunkStatus::NoiseBiomes => RawStatus::Empty,
        ChunkStatus::Biomes => RawStatus::Biomes,
        ChunkStatus::Terrain => RawStatus::Terrain,
        _ => RawStatus::Features,
    }
}

fn raw_kind(kind: Heightmap) -> HeightmapKind {
    match kind {
        Heightmap::WorldSurfaceWg => HeightmapKind::WorldSurfaceWg,
        Heightmap::WorldSurface => HeightmapKind::WorldSurface,
        Heightmap::OceanFloorWg => HeightmapKind::OceanFloorWg,
        Heightmap::OceanFloor => HeightmapKind::OceanFloor,
        Heightmap::MotionBlocking => HeightmapKind::MotionBlocking,
        Heightmap::MotionBlockingNoLeaves => HeightmapKind::MotionBlockingNoLeaves,
    }
}

fn unpack_quart(slot: usize) -> [i32; 3] {
    [(slot & 3) as i32, (slot >> 4 & 3) as i32, (slot >> 2 & 3) as i32]
}

fn unpack_heights(packing: HeightPacking, longs: &[u64]) -> [u16; 256] {
    std::array::from_fn(|column| packing.get(longs, column) as u16)
}

fn pack_heights(packing: HeightPacking, heights: &[u16]) -> Vec<u64> {
    let mut longs = vec![0u64; packing.longs()];
    for (column, &height) in heights.iter().enumerate() {
        packing.set(&mut longs, column, u64::from(height));
    }
    longs
}

fn block_entity([x, y, z]: [i32; 3], entity: &BlockEntity) -> Compound {
    let type_name = |kind: u16| {
        calcite_data::registry(BLOCK_ENTITY_TYPES)
            .and_then(|types| types.name_of(usize::from(kind)))
            .unwrap_or(PENDING)
    };
    let mut tag = Compound::new();
    let id = match entity {
        BlockEntity::Pending => PENDING,
        BlockEntity::Container { kind, .. } | BlockEntity::Other(kind) | BlockEntity::Loaded { kind, .. } => type_name(*kind),
        BlockEntity::Spawner { .. } => "minecraft:mob_spawner",
        BlockEntity::Beehive { .. } => "minecraft:beehive",
        BlockEntity::Gateway { .. } => "minecraft:end_gateway",
    };
    tag.insert("id".to_owned(), Tag::String(id.to_owned()));
    tag.insert("x".to_owned(), Tag::Int(x));
    tag.insert("y".to_owned(), Tag::Int(y));
    tag.insert("z".to_owned(), Tag::Int(z));
    match entity {
        BlockEntity::Container { loot_table: Some((table, seed)), .. } => {
            tag.insert("LootTable".to_owned(), Tag::String((*table).to_owned()));
            tag.insert("LootTableSeed".to_owned(), Tag::Long(*seed));
        }
        BlockEntity::Gateway { exit, exact } => {
            tag.insert("Age".to_owned(), Tag::Long(0));
            if let Some(exit) = exit {
                tag.insert("exit_portal".to_owned(), Tag::IntArray(exit.to_vec()));
            }
            if *exact {
                tag.insert("ExactTeleport".to_owned(), Tag::Byte(1));
            }
        }
        BlockEntity::Beehive { bees } => {
            tag.insert("bees".to_owned(), Tag::List(bees.iter().map(|&ticks| occupant(ticks)).collect()));
        }
        BlockEntity::Spawner { entity } => Spawner::generated(*entity).save(&mut tag),
        BlockEntity::Loaded { data, .. } => {
            for (key, value) in data.iter() {
                if !matches!(key, "id" | "x" | "y" | "z") {
                    tag.insert(key.to_owned(), value.clone());
                }
            }
        }
        _ => {}
    }
    tag.into_java_order()
}

fn saved_position(tag: &Compound) -> Option<[i32; 3]> {
    Some([tag.int("x")?, tag.int("y")?, tag.int("z")?])
}

fn loaded_block_entity(tag: &Compound) -> Option<([i32; 3], BlockEntity)> {
    let position = saved_position(tag)?;
    let id = tag.string("id")?;
    if id == PENDING {
        return Some((position, BlockEntity::Pending));
    }
    let kind = calcite_data::registry(BLOCK_ENTITY_TYPES)?.id_of(id)?;
    Some((position, BlockEntity::Loaded { kind: u16::try_from(kind).ok()?, data: Box::new(tag.clone()) }))
}

fn load_ticks(into: &mut Ticks, saved: &Option<Tag>, kind: impl Fn(&str) -> Option<u16>) {
    let Some(Tag::List(saved)) = saved else {
        return;
    };
    for tick in saved {
        let Tag::Compound(tick) = tick else {
            continue;
        };
        let (Some(name), Some(x), Some(y), Some(z)) = (tick.string("i"), tick.int("x"), tick.int("y"), tick.int("z")) else {
            continue;
        };
        if let Some(kind) = kind(name) {
            into.schedule(Tick { kind, position: [x, y, z], priority: tick.int("p").unwrap_or(0), delay: tick.int("t").unwrap_or(0) });
        }
    }
}

fn block_name(kind: u16) -> Option<&'static str> {
    Block::from_id(kind).map(|block| block.name())
}

fn fluid_name(kind: u16) -> Option<&'static str> {
    calcite_data::registry(FLUIDS).and_then(|fluids| fluids.name_of(usize::from(kind)))
}

fn named(ticks: &Ticks, name: fn(u16) -> Option<&'static str>) -> Ticks {
    let mut kept = Ticks::default();
    for tick in ticks.list().iter().filter(|tick| name(tick.kind).is_some()) {
        kept.schedule(*tick);
    }
    kept
}

fn ticks(ticks: &Ticks, name: impl Fn(u16) -> Option<&'static str>) -> Tag {
    let saved = ticks
        .list()
        .iter()
        .filter_map(|tick| {
            let mut tag = Compound::new();
            let [x, y, z] = tick.position;
            tag.insert("i".to_owned(), Tag::String(name(tick.kind)?.to_owned()));
            tag.insert("x".to_owned(), Tag::Int(x));
            tag.insert("y".to_owned(), Tag::Int(y));
            tag.insert("z".to_owned(), Tag::Int(z));
            tag.insert("t".to_owned(), Tag::Int(tick.delay));
            tag.insert("p".to_owned(), Tag::Int(tick.priority));
            Some(Tag::Compound(tag.into_java_order()))
        })
        .collect();
    Tag::List(saved)
}
