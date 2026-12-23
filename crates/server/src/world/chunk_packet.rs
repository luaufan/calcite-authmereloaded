use calcite_data::packets::play::clientbound;
use calcite_protocol::{PacketWriter, write_varint};
use calcite_nbt::Tag;
use calcite_world::{Chunk, Container, HeightmapKind, Palette};

use super::Level;
use super::block_entities::BlockEntities;

const CLIENT_HEIGHTMAPS: [(i32, HeightmapKind); 3] = [
    (1, HeightmapKind::WorldSurface),
    (5, HeightmapKind::MotionBlockingNoLeaves),
    (4, HeightmapKind::MotionBlocking),
];
const EMPTY_NBT: u8 = 0;

pub fn encode<'a>(
    level: &Level,
    x: i32,
    z: i32,
    entities: &BlockEntities,
    neighbor: impl Fn(i32, i32) -> Option<&'a Chunk>,
) -> Vec<u8> {
    let chunk = neighbor(0, 0).expect("a sent chunk is loaded");
    let mut packet = PacketWriter::new(clientbound::LEVEL_CHUNK_WITH_LIGHT);
    packet.i32(x).i32(z).varint(CLIENT_HEIGHTMAPS.len() as i32);
    for (id, kind) in CLIENT_HEIGHTMAPS {
        let longs = chunk.heightmap(kind);
        packet.varint(id).varint(longs.len() as i32);
        for &long in longs {
            packet.i64(long as i64);
        }
    }
    let mut sections = Vec::with_capacity(4096);
    for section in chunk.sections.iter() {
        sections.extend_from_slice(&(section.non_air as i16).to_be_bytes());
        sections.extend_from_slice(&(section.fluids as i16).to_be_bytes());
        write_container(&mut sections, &section.blocks);
        write_container(&mut sections, &section.biomes);
    }
    packet
        .varint(sections.len() as i32)
        .bytes(&sections)
        .varint(entities.len() as i32);
    for entity in entities.iter() {
        let [x, y, z] = entity.pos;
        packet
            .u8((((x & 15) << 4) | (z & 15)) as u8)
            .i16(y as i16)
            .varint(i32::from(entity.kind));
        let tag = entity.update_tag();
        if tag.is_empty() {
            packet.u8(EMPTY_NBT);
        } else {
            packet.nbt(&Tag::Compound(tag));
        }
    }
    super::light::write_light_data(
        &mut packet,
        level.light.column((x, z)),
        level.light.min_light_section(),
        level.light.light_section_count(),
        None,
    );
    packet.finish()
}

pub(super) fn write_container(out: &mut Vec<u8>, container: &Container) {
    out.push(container.bits());
    match container.palette() {
        Palette::Single(value) => write_varint(out, value as i32),
        Palette::Indirect(entries) => {
            write_varint(out, entries.len() as i32);
            for entry in entries.iter() {
                write_varint(out, entry as i32);
            }
        }
        Palette::Global => {}
    }
    container.with_words(|words| {
        for long in words {
            out.extend_from_slice(&long.to_be_bytes());
        }
    });
}
