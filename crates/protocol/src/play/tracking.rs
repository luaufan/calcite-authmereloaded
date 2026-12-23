use calcite_math::JavaFloat;
use calcite_data::packets::play::clientbound;

use crate::reader::{DecodeError, Reader};
use crate::writer::PacketWriter;

const LP_DATA_BITS_MAX: f64 = 32766.0;
const LP_ABS_MAX: f64 = 1.7179869183E10;
const LP_ABS_MIN: f64 = 3.051944088384301E-5;
const LP_SCALE_MASK: i64 = 3;
const LP_CONTINUATION: i64 = 4;
const LP_X_OFFSET: u32 = 3;
const LP_Y_OFFSET: u32 = 18;
const LP_Z_OFFSET: u32 = 33;
const LP_DATA_MASK: i64 = 32767;
const PATH_LINEAR: i32 = 0;
const PATH_STEPPED: i32 = 1;
const MORE_SLOTS: u8 = 0x80;
const WAYPOINT_BYTES: usize = 64;

pub enum Delta<'a> {
    Linear([i16; 3]),
    Stepped(&'a [([i16; 3], i32)], bool),
}

impl Delta<'_> {
    fn steps(&self) -> i32 {
        match self {
            Delta::Linear(_) => 0,
            Delta::Stepped(steps, _) => steps.len() as i32,
        }
    }

    fn write(&self, packet: &mut PacketWriter) {
        match self {
            Delta::Linear(delta) => {
                write_shorts(packet, *delta);
            }
            Delta::Stepped(steps, start_immediately) => {
                packet.bool(*start_immediately);
                for &(delta, ticks) in *steps {
                    packet.varint(ticks);
                    write_shorts(packet, delta);
                }
            }
        }
    }
}

pub enum Path<'a> {
    Linear([f64; 3]),
    Stepped(&'a [([f64; 3], i32)], bool),
}

pub struct Spawned {
    pub id: i32,
    pub uuid: u128,
    pub entity_type: i32,
    pub position: [f64; 3],
    pub movement: [f64; 3],
    pub x_rot: i8,
    pub y_rot: i8,
    pub head: i8,
    pub data: i32,
}

pub enum WaypointShape {
    Empty,
    Block([i32; 3]),
    Chunk(i32, i32),
    Azimuth(f32),
}

pub struct WaypointIcon<'a> {
    pub style: &'a str,
    pub color: Option<i32>,
}

pub fn bundle_delimiter() -> Vec<u8> {
    PacketWriter::new(clientbound::BUNDLE_DELIMITER).finish()
}

pub fn add_entity(spawned: &Spawned) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::ADD_ENTITY);
    packet
        .varint(spawned.id)
        .uuid(spawned.uuid)
        .varint(spawned.entity_type);
    let [x, y, z] = spawned.position;
    packet.f64(x).f64(y).f64(z);
    write_lp_vec3(&mut packet, spawned.movement);
    packet
        .u8(spawned.x_rot as u8)
        .u8(spawned.y_rot as u8)
        .u8(spawned.head as u8)
        .varint(spawned.data);
    packet.finish()
}

pub fn remove_entities(ids: &[i32]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::REMOVE_ENTITIES);
    packet.varint(ids.len() as i32);
    for &id in ids {
        packet.varint(id);
    }
    packet.finish()
}

pub fn vehicle_position([x, y, z]: [f64; 3], [yaw, pitch]: [f32; 2]) -> Vec<u8> {
    PacketWriter::new(clientbound::MOVE_VEHICLE).f64(x).f64(y).f64(z).f32(yaw).f32(pitch).finish()
}

pub fn set_passengers(vehicle: i32, passengers: &[i32]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SET_PASSENGERS);
    packet.varint(vehicle).varint(passengers.len() as i32);
    for &passenger in passengers {
        packet.varint(passenger);
    }
    packet.finish()
}

pub fn set_entity_link(source: i32, holder: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_ENTITY_LINK).i32(source).i32(holder).finish()
}

pub fn move_entity_pos(id: i32, delta: &Delta, on_ground: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::MOVE_ENTITY_POS);
    packet.varint(id).varint(properties(on_ground, delta));
    delta.write(&mut packet);
    packet.finish()
}

pub fn move_entity_pos_rot(id: i32, delta: &Delta, [y_rot, x_rot]: [i8; 2], on_ground: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::MOVE_ENTITY_POS_ROT);
    packet.varint(id).varint(properties(on_ground, delta));
    delta.write(&mut packet);
    packet.u8(y_rot as u8).u8(x_rot as u8);
    packet.finish()
}

pub fn move_entity_rot(id: i32, [y_rot, x_rot]: [i8; 2], on_ground: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::MOVE_ENTITY_ROT);
    packet.varint(id).bool(on_ground).u8(y_rot as u8).u8(x_rot as u8);
    packet.finish()
}

pub fn entity_position_sync(id: i32, path: &Path, [y_rot, x_rot, y_head_rot]: [f32; 3], on_ground: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::ENTITY_POSITION_SYNC);
    packet.varint(id);
    match path {
        Path::Linear(position) => {
            packet.varint(PATH_LINEAR);
            write_doubles(&mut packet, *position);
        }
        Path::Stepped(steps, start_immediately) => {
            packet.varint(PATH_STEPPED).varint(steps.len() as i32);
            for &(position, ticks) in *steps {
                write_doubles(&mut packet, position);
                packet.varint(ticks);
            }
            packet.bool(*start_immediately);
        }
    }
    packet.f32(y_rot).f32(x_rot).f32(y_head_rot).bool(on_ground);
    packet.finish()
}

pub fn teleport_entity(id: i32, position: [f64; 3], delta: [f64; 3], [y_rot, x_rot]: [f32; 2], relatives: i32, on_ground: bool) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::TELEPORT_ENTITY);
    packet.varint(id);
    write_doubles(&mut packet, position);
    write_doubles(&mut packet, delta);
    packet.f32(y_rot).f32(x_rot).i32(relatives).bool(on_ground);
    packet.finish()
}

pub fn rotate_head(id: i32, head: i8) -> Vec<u8> {
    PacketWriter::new(clientbound::ROTATE_HEAD)
        .varint(id)
        .u8(head as u8)
        .finish()
}

pub fn add_entity_motion(id: i32, impulse: [f64; 3]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::ADD_ENTITY_MOTION);
    packet.varint(id);
    write_lp_vec3(&mut packet, impulse);
    packet.finish()
}

pub fn set_entity_motion(id: i32, movement: [f64; 3]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SET_ENTITY_MOTION);
    packet.varint(id);
    write_lp_vec3(&mut packet, movement);
    packet.finish()
}

pub fn projectile_power(id: i32, power: f64) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::PROJECTILE_POWER);
    packet.varint(id);
    packet.f64(power);
    packet.finish()
}

pub fn set_equipment(id: i32, slots: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SET_EQUIPMENT);
    packet.varint(id);
    for (index, (slot, item)) in slots.iter().enumerate() {
        let more = index + 1 != slots.len();
        packet.u8(if more { slot | MORE_SLOTS } else { *slot });
        packet.bytes(item);
    }
    packet.finish()
}

pub fn waypoint(
    operation: i32,
    uuid: u128,
    icon: &WaypointIcon,
    shape: &WaypointShape,
) -> Result<Vec<u8>, crate::writer::EncodeError> {
    let mut packet = PacketWriter::with_capacity(clientbound::WAYPOINT, WAYPOINT_BYTES);
    packet
        .varint(operation)
        .bool(true)
        .uuid(uuid)
        .utf(icon.style, crate::reader::MAX_STRING)?
        .bool(icon.color.is_some());
    if let Some(color) = icon.color {
        packet.u8((color >> 16) as u8).u8((color >> 8) as u8).u8(color as u8);
    }
    match *shape {
        WaypointShape::Empty => packet.varint(0),
        WaypointShape::Block([x, y, z]) => packet.varint(1).varint(x).varint(y).varint(z),
        WaypointShape::Chunk(x, z) => packet.varint(2).varint(x).varint(z),
        WaypointShape::Azimuth(angle) => packet.varint(3).f32(angle),
    };
    Ok(packet.finish())
}

fn properties(on_ground: bool, delta: &Delta) -> i32 {
    i32::from(on_ground) | delta.steps() << 1
}

fn write_shorts(packet: &mut PacketWriter, [x, y, z]: [i16; 3]) {
    packet.i16(x).i16(y).i16(z);
}

fn write_doubles(packet: &mut PacketWriter, [x, y, z]: [f64; 3]) {
    packet.f64(x).f64(y).f64(z);
}

pub(super) fn write_lp_vec3(packet: &mut PacketWriter, value: [f64; 3]) {
    let [x, y, z] = value.map(sanitize);
    let chessboard = x.abs().max(y.abs().max(z.abs()));
    if chessboard < LP_ABS_MIN {
        packet.u8(0);
        return;
    }
    let scale = chessboard.ceil() as i64;
    let partial = scale & LP_SCALE_MASK != scale;
    let markers = if partial { scale & LP_SCALE_MASK | LP_CONTINUATION } else { scale };
    let scaled = |value: f64| lp_pack(value / scale as f64);
    let buffer = markers
        | scaled(x) << LP_X_OFFSET
        | scaled(y) << LP_Y_OFFSET
        | scaled(z) << LP_Z_OFFSET;
    packet
        .u8(buffer as u8)
        .u8((buffer >> 8) as u8)
        .i32((buffer >> 16) as i32);
    if partial {
        packet.varint((scale >> 2) as i32);
    }
}

fn sanitize(value: f64) -> f64 {
    if value.is_nan() { 0.0 } else { value.java_clamp(-LP_ABS_MAX, LP_ABS_MAX) }
}

fn lp_pack(value: f64) -> i64 {
    calcite_java::round_double((value * 0.5 + 0.5) * LP_DATA_BITS_MAX)
}

pub(super) fn read_lp_vec3(reader: &mut Reader) -> Result<[f64; 3], DecodeError> {
    let lowest = i64::from(reader.u8()?);
    if lowest == 0 {
        return Ok([0.0; 3]);
    }
    let middle = i64::from(reader.u8()?);
    let highest = i64::from(reader.i32()? as u32);
    let buffer = highest << 16 | middle << 8 | lowest;
    let mut scale = lowest & LP_SCALE_MASK;
    if lowest & LP_CONTINUATION == LP_CONTINUATION {
        scale |= (i64::from(reader.varint()?) & 0xFFFF_FFFF) << 2;
    }
    let unpack = |shift: u32| ((buffer >> shift & LP_DATA_MASK) as f64).min(LP_DATA_BITS_MAX) * 2.0 / LP_DATA_BITS_MAX - 1.0;
    Ok([LP_X_OFFSET, LP_Y_OFFSET, LP_Z_OFFSET].map(|shift| unpack(shift) * scale as f64))
}

pub struct CartStep {
    pub position: [f64; 3],
    pub movement: [f64; 3],
    pub rotation: [i8; 2],
    pub weight: f32,
}

pub fn move_minecart_along_track(id: i32, steps: &[CartStep]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::MOVE_MINECART_ALONG_TRACK);
    packet.varint(id).varint(i32::try_from(steps.len()).unwrap_or(i32::MAX));
    for step in steps {
        write_doubles(&mut packet, step.position);
        write_doubles(&mut packet, step.movement);
        packet.u8(step.rotation[0] as u8).u8(step.rotation[1] as u8).f32(step.weight);
    }
    packet.finish()
}
