pub mod end_city;
pub mod fortress;
pub mod mansion;
pub mod mineshaft;
pub mod monument;
pub mod ruined_portal;
pub mod scattered_templates;
pub mod simple;
pub mod stronghold;

use calcite_data::Direction;

use crate::definition::PortalPlacement;
use crate::geometry::BoundingBox;
use crate::place::monument::Layout;
use fortress::FortressData;
use mineshaft::Shaft;
use ruined_portal::PortalProperties;
use stronghold::StrongholdData;

pub enum LegacyData {
    None,
    Scattered(ScatteredData),
    Shipwreck { beached: bool, height_adjusted: bool },
    OceanRuin { integrity: f32, warm: bool, large: bool },
    RuinedPortal { placement: PortalPlacement, properties: PortalProperties },
    Mineshaft { mesa: bool, shaft: Shaft },
    Fortress(FortressData),
    Stronghold(StrongholdData),
    EndCity { overwrite: bool },
    Monument(Box<Layout>),
}

pub const MAIN_CHEST: usize = 0;
pub const HIDDEN_CHEST: usize = 1;
pub const FIRST_TRAP: usize = 2;
pub const SECOND_TRAP: usize = 3;
pub const WITCH: usize = 0;
pub const CAT: usize = 1;

pub struct ScatteredData {
    pub width: i32,
    pub height: i32,
    pub depth: i32,
    pub height_position: i32,
    pub placed: [bool; 4],
    pub sand: Vec<[i32; 3]>,
    pub roof: Option<[i32; 3]>,
}

impl ScatteredData {
    pub fn new([width, height, depth]: [i32; 3]) -> ScatteredData {
        ScatteredData {
            width,
            height,
            depth,
            height_position: -1,
            placed: [false; 4],
            sand: Vec::new(),
            roof: None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Side {
    Forward,
    Left,
    Right,
}

pub fn exit(bb: &BoundingBox, orientation: Direction, side: Side, a: i32, b: i32) -> Option<([i32; 3], Direction)> {
    Some(match (side, orientation) {
        (Side::Forward, Direction::North) => ([bb.min_x + a, bb.min_y + b, bb.min_z - 1], orientation),
        (Side::Forward, Direction::South) => ([bb.min_x + a, bb.min_y + b, bb.max_z + 1], orientation),
        (Side::Forward, Direction::West) => ([bb.min_x - 1, bb.min_y + b, bb.min_z + a], orientation),
        (Side::Forward, Direction::East) => ([bb.max_x + 1, bb.min_y + b, bb.min_z + a], orientation),
        (Side::Left, Direction::North | Direction::South) => ([bb.min_x - 1, bb.min_y + a, bb.min_z + b], Direction::West),
        (Side::Left, Direction::West | Direction::East) => ([bb.min_x + b, bb.min_y + a, bb.min_z - 1], Direction::North),
        (Side::Right, Direction::North | Direction::South) => ([bb.max_x + 1, bb.min_y + a, bb.min_z + b], Direction::East),
        (Side::Right, Direction::West | Direction::East) => ([bb.min_x + b, bb.min_y + a, bb.max_z + 1], Direction::South),
        _ => return None,
    })
}
