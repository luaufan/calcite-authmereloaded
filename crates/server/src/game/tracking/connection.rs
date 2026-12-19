use calcite_java::mth::atan2;
use calcite_protocol::play::{self, WaypointIcon, WaypointShape};

use crate::config::Tracking;
use crate::game::play::{Emblem, WaypointReceiver, WaypointSource, chunk_of};

const TRACK: i32 = 0;
const UNTRACK: i32 = 1;
const UPDATE: i32 = 2;
const BLACK: usize = 0;

#[derive(Clone)]
pub struct Icon {
    style: Option<String>,
    color: Option<i32>,
}

pub enum Connection {
    Block { icon: Icon, last: [i32; 3] },
    Chunk { icon: Icon, last: (i32, i32) },
    Azimuth { icon: Icon, last_angle: f32 },
}

impl Connection {
    pub fn make(source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking, emblem: &dyn Fn() -> Option<Emblem>) -> Option<Connection> {
        if source.first_tick || ignores(source, receiver) {
            return None;
        }
        let emblem = emblem()?;
        let team_color = emblem.team_color.map(|color| match color {
            BLACK => tuning.black_team_color,
            other => tuning.team_colors[other],
        });
        let icon = Icon {
            style: emblem.icon.style,
            color: emblem.icon.color.or(team_color),
        };
        Some(if really_far(source, receiver, tuning) {
            Connection::Azimuth {
                icon,
                last_angle: angle(source, receiver),
            }
        } else if !chunk_visible(chunk_of(source.position), receiver) {
            Connection::Chunk {
                icon,
                last: chunk_of(source.position),
            }
        } else {
            Connection::Block {
                icon,
                last: block_of(source.position),
            }
        })
    }

    pub fn connect(&self, source: &WaypointSource, tuning: &Tracking) -> Vec<u8> {
        let (icon, shape) = match self {
            Connection::Block { icon, last } => (icon, WaypointShape::Block(*last)),
            Connection::Chunk { icon, last: (x, z) } => (icon, WaypointShape::Chunk(*x, *z)),
            Connection::Azimuth { icon, last_angle } => (icon, WaypointShape::Azimuth(*last_angle)),
        };
        packet(TRACK, source.uuid, Some(icon), &shape, tuning)
    }

    pub fn disconnect(source: &WaypointSource, tuning: &Tracking) -> Vec<u8> {
        packet(UNTRACK, source.uuid, None, &WaypointShape::Empty, tuning)
    }

    pub fn refresh(&mut self, source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking) -> Result<Option<Vec<u8>>, ()> {
        match self {
            Connection::Block { icon, last } => {
                let current = block_of(source.position);
                let dist = manhattan(*last, current);
                if dist > tuning.connection_reach || ignores(source, receiver) {
                    return Err(());
                }
                if dist <= 0 {
                    return Ok(None);
                }
                *last = current;
                Ok(Some(packet(UPDATE, source.uuid, Some(icon), &WaypointShape::Block(current), tuning)))
            }
            Connection::Chunk { icon, last } => {
                let current = chunk_of(source.position);
                let dist = chessboard(*last, current);
                if dist > tuning.connection_reach || ignores(source, receiver) || chunk_visible(*last, receiver) {
                    return Err(());
                }
                if dist <= 0 {
                    return Ok(None);
                }
                *last = current;
                Ok(Some(packet(UPDATE, source.uuid, Some(icon), &WaypointShape::Chunk(current.0, current.1), tuning)))
            }
            Connection::Azimuth { icon, last_angle } => {
                if ignores(source, receiver) || chunk_visible(chunk_of(source.position), receiver) || !really_far(source, receiver, tuning) {
                    return Err(());
                }
                let current = angle(source, receiver);
                if (current - *last_angle).abs() <= tuning.azimuth_tolerance {
                    return Ok(None);
                }
                *last_angle = current;
                Ok(Some(packet(UPDATE, source.uuid, Some(icon), &WaypointShape::Azimuth(current), tuning)))
            }
        }
    }
}

fn packet(operation: i32, uuid: u128, icon: Option<&Icon>, shape: &WaypointShape, tuning: &Tracking) -> Vec<u8> {
    let icon = WaypointIcon {
        style: icon.and_then(|icon| icon.style.as_deref()).unwrap_or(&tuning.waypoint_style),
        color: icon.and_then(|icon| icon.color),
    };
    play::waypoint(operation, uuid, &icon, shape).expect("the waypoint style was checked at startup")
}

fn ignores(source: &WaypointSource, receiver: &WaypointReceiver) -> bool {
    if receiver.spectator {
        return false;
    }
    if source.spectator || source.carried.contains(&receiver.uuid) {
        return true;
    }
    let range = source.transmit_range.min(receiver.receive_range);
    f64::from(distance(source, receiver)) >= range
}

fn really_far(source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking) -> bool {
    distance(source, receiver) > tuning.really_far
}

fn chunk_visible(chunk: (i32, i32), receiver: &WaypointReceiver) -> bool {
    receiver.view.is_some_and(|view| view.in_view_distance(chunk))
}

fn distance(source: &WaypointSource, receiver: &WaypointReceiver) -> f32 {
    let [x, y, z] = [0, 1, 2].map(|axis| (source.position[axis] - receiver.position[axis]) as f32);
    f64::from(x * x + y * y + z * z).sqrt() as f32
}

fn angle(source: &WaypointSource, receiver: &WaypointReceiver) -> f32 {
    let dx = receiver.position[0] - source.position[0];
    let dz = receiver.position[2] - source.position[2];
    atan2(dx, -dz) as f32
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(calcite_java::mth::floor)
}

fn manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    let [x, y, z] = [0, 1, 2].map(|axis| b[axis].wrapping_sub(a[axis]).wrapping_abs() as f32);
    (x + y + z) as i32
}

fn chessboard(a: (i32, i32), b: (i32, i32)) -> i32 {
    let x = b.0.wrapping_sub(a.0).wrapping_abs();
    let z = b.1.wrapping_sub(a.1).wrapping_abs();
    x.max(z)
}
