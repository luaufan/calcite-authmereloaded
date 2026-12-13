use calcite_data::packets::play::serverbound;

use super::Serverbound;
use super::interaction::{pack_position, unpack_block_position};
use crate::reader::{DecodeError, MAX_STRING, Reader};
use crate::writer::PacketWriter;

const COMMAND_MODES: i32 = 3;
const STRUCTURE_UPDATES: i32 = 4;
const STRUCTURE_MODES: i32 = 4;
const MIRRORS: i32 = 3;
const ROTATIONS: i32 = 4;
const MAX_OFFSET: i8 = 48;
const MAX_SIZE: i8 = 48;
const METADATA_CHARS: usize = 128;
const TRACK_OUTPUT: u8 = 1;
const CONDITIONAL: u8 = 2;
const AUTOMATIC: u8 = 4;
const IGNORE_ENTITIES: u8 = 1;
const SHOW_AIR: u8 = 2;
const SHOW_BOUNDING_BOX: u8 = 4;
const STRICT: u8 = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct CommandBlockEdit {
    pub pos: [i32; 3],
    pub command: String,
    pub mode: i32,
    pub track_output: bool,
    pub conditional: bool,
    pub automatic: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructureBlockEdit {
    pub pos: [i32; 3],
    pub update: i32,
    pub mode: i32,
    pub name: String,
    pub offset: [i32; 3],
    pub size: [i32; 3],
    pub mirror: i32,
    pub rotation: i32,
    pub data: String,
    pub integrity: f32,
    pub seed: i64,
    pub ignore_entities: bool,
    pub strict: bool,
    pub show_air: bool,
    pub show_bounding_box: bool,
}

fn read_enum(reader: &mut Reader, count: i32) -> Result<i32, DecodeError> {
    let ordinal = reader.varint()?;
    if (0..count).contains(&ordinal) { Ok(ordinal) } else { Err(DecodeError::BadEnum) }
}

fn read_clamped(reader: &mut Reader, min: i8, max: i8) -> Result<[i32; 3], DecodeError> {
    let mut values = [0; 3];
    for value in &mut values {
        *value = i32::from(reader.i8()?.clamp(min, max));
    }
    Ok(values)
}

pub(super) fn read_set_command_block(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let pos = unpack_block_position(reader.i64()?);
    let command = reader.utf(MAX_STRING)?;
    let mode = read_enum(reader, COMMAND_MODES)?;
    let flags = reader.u8()?;
    Ok(Serverbound::SetCommandBlock(CommandBlockEdit {
        pos,
        command,
        mode,
        track_output: flags & TRACK_OUTPUT != 0,
        conditional: flags & CONDITIONAL != 0,
        automatic: flags & AUTOMATIC != 0,
    }))
}

pub(super) fn read_set_command_minecart(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::SetCommandMinecart {
        entity: reader.varint()?,
        command: reader.utf(MAX_STRING)?,
        track_output: reader.bool()?,
    })
}

pub(super) fn read_set_structure_block(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let pos = unpack_block_position(reader.i64()?);
    let update = read_enum(reader, STRUCTURE_UPDATES)?;
    let mode = read_enum(reader, STRUCTURE_MODES)?;
    let name = reader.utf(MAX_STRING)?;
    let offset = read_clamped(reader, -MAX_OFFSET, MAX_OFFSET)?;
    let size = read_clamped(reader, 0, MAX_SIZE)?;
    let mirror = read_enum(reader, MIRRORS)?;
    let rotation = reader.varint()?.rem_euclid(ROTATIONS);
    let data = reader.utf(METADATA_CHARS)?;
    let raw_integrity = reader.f32()?;
    let integrity = if raw_integrity < 0.0 { 0.0 } else { raw_integrity.min(1.0) };
    let seed = reader.varlong()?;
    let flags = reader.u8()?;
    Ok(Serverbound::SetStructureBlock(Box::new(StructureBlockEdit {
        pos,
        update,
        mode,
        name,
        offset,
        size,
        mirror,
        rotation,
        data,
        integrity,
        seed,
        ignore_entities: flags & IGNORE_ENTITIES != 0,
        strict: flags & STRICT != 0,
        show_air: flags & SHOW_AIR != 0,
        show_bounding_box: flags & SHOW_BOUNDING_BOX != 0,
    })))
}

fn flags(bits: &[(bool, u8)]) -> u8 {
    bits.iter().filter(|(set, _)| *set).fold(0, |flags, (_, bit)| flags | bit)
}

pub fn set_command_block(edit: &CommandBlockEdit) -> Vec<u8> {
    let flags = flags(&[(edit.track_output, TRACK_OUTPUT), (edit.conditional, CONDITIONAL), (edit.automatic, AUTOMATIC)]);
    let mut packet = PacketWriter::new(serverbound::SET_COMMAND_BLOCK);
    packet.i64(pack_position(edit.pos));
    packet.utf(&edit.command, MAX_STRING).expect("a command fits");
    packet.varint(edit.mode).u8(flags).finish()
}

pub fn set_command_minecart(entity: i32, command: &str, track_output: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::SET_COMMAND_MINECART);
    packet.varint(entity);
    packet.utf(command, MAX_STRING).expect("a command fits");
    packet.bool(track_output).finish()
}

pub fn set_structure_block(edit: &StructureBlockEdit) -> Vec<u8> {
    let flags = flags(&[
        (edit.ignore_entities, IGNORE_ENTITIES),
        (edit.show_air, SHOW_AIR),
        (edit.show_bounding_box, SHOW_BOUNDING_BOX),
        (edit.strict, STRICT),
    ]);
    let mut packet = PacketWriter::new(serverbound::SET_STRUCTURE_BLOCK);
    packet.i64(pack_position(edit.pos)).varint(edit.update).varint(edit.mode);
    packet.utf(&edit.name, MAX_STRING).expect("a name fits");
    for value in edit.offset.into_iter().chain(edit.size) {
        packet.u8(value as u8);
    }
    packet.varint(edit.mirror).varint(edit.rotation);
    packet.utf(&edit.data, METADATA_CHARS).expect("metadata fits");
    packet.f32(edit.integrity).varlong(edit.seed).u8(flags).finish()
}

const TEST_BLOCK_MODES: i32 = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct JigsawEdit {
    pub pos: [i32; 3],
    pub name: String,
    pub target: String,
    pub pool: String,
    pub final_state: String,
    pub joint: String,
    pub selection_priority: i32,
    pub placement_priority: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JigsawGenerate {
    pub pos: [i32; 3],
    pub levels: i32,
    pub keep_jigsaws: bool,
}

pub(super) fn read_set_jigsaw_block(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::SetJigsawBlock(Box::new(JigsawEdit {
        pos: unpack_block_position(reader.i64()?),
        name: reader.identifier()?,
        target: reader.identifier()?,
        pool: reader.identifier()?,
        final_state: reader.utf(MAX_STRING)?,
        joint: reader.utf(MAX_STRING)?,
        selection_priority: reader.varint()?,
        placement_priority: reader.varint()?,
    })))
}

pub(super) fn read_jigsaw_generate(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::JigsawGenerate(JigsawGenerate { pos: unpack_block_position(reader.i64()?), levels: reader.varint()?, keep_jigsaws: reader.bool()? }))
}

pub fn jigsaw_generate(generate: &JigsawGenerate) -> Vec<u8> {
    let mut packet = PacketWriter::new(serverbound::JIGSAW_GENERATE);
    packet.i64(pack_position(generate.pos)).varint(generate.levels).bool(generate.keep_jigsaws).finish()
}

pub(super) fn read_set_test_block(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let pos = unpack_block_position(reader.i64()?);
    let mode = reader.varint()?;
    let mode = if (0..TEST_BLOCK_MODES).contains(&mode) { mode as u8 } else { 0 };
    Ok(Serverbound::SetTestBlock { pos, mode, message: reader.utf(MAX_STRING)? })
}
