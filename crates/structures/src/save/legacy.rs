use calcite_nbt::{Compound, Tag};

use super::names::{DOORS, name_of, value_of};
use super::{Writer, read_box, write_box};
use crate::geometry::{data_2d, from_2d};
use crate::kind::PieceKind;
use crate::legacy::fortress::FortressData;
use crate::legacy::mineshaft::Shaft;
use crate::legacy::stronghold::{Room, StrongholdData};
use crate::legacy::{CAT, FIRST_TRAP, HIDDEN_CHEST, LegacyData, MAIN_CHEST, SECOND_TRAP, ScatteredData, WITCH};
use crate::tuning::FortressPiece;
use calcite_data::Direction;

const DESERT_CHESTS: [(usize, &str); 4] = [(0, "hasPlacedChest0"), (1, "hasPlacedChest1"), (2, "hasPlacedChest2"), (3, "hasPlacedChest3")];
const JUNGLE_FLAGS: [(usize, &str); 4] = [
    (MAIN_CHEST, "placedMainChest"),
    (HIDDEN_CHEST, "placedHiddenChest"),
    (FIRST_TRAP, "placedTrap1"),
    (SECOND_TRAP, "placedTrap2"),
];
const HUT_FLAGS: [(usize, &str); 2] = [(WITCH, "Witch"), (CAT, "Cat")];

fn scattered_flags(kind: PieceKind) -> &'static [(usize, &'static str)] {
    match kind {
        PieceKind::DesertPyramidPiece => &DESERT_CHESTS,
        PieceKind::JunglePyramidPiece => &JUNGLE_FLAGS,
        PieceKind::SwamplandHut => &HUT_FLAGS,
        _ => &[],
    }
}

pub fn save(kind: PieceKind, data: &LegacyData, tag: &mut Writer) {
    match data {
        LegacyData::Scattered(scattered) => {
            tag.int("Width", scattered.width);
            tag.int("Height", scattered.height);
            tag.int("Depth", scattered.depth);
            tag.int("HPos", scattered.height_position);
            for &(slot, key) in scattered_flags(kind) {
                tag.boolean(key, scattered.placed[slot]);
            }
        }
        LegacyData::Mineshaft { mesa, shaft } => {
            tag.int("MST", i32::from(*mesa));
            match shaft {
                Shaft::Corridor { has_rails, spider_corridor, has_placed_spider, sections } => {
                    tag.boolean("hr", *has_rails);
                    tag.boolean("sc", *spider_corridor);
                    tag.boolean("hps", *has_placed_spider);
                    tag.int("Num", *sections);
                }
                Shaft::Crossing { direction, two_floored } => {
                    tag.boolean("tf", *two_floored);
                    tag.put("D", Tag::Byte(data_2d(*direction) as i8));
                }
                Shaft::Room { entrances } => tag.put("Entrances", Tag::List(entrances.iter().map(write_box).collect())),
                Shaft::Stairs => {}
            }
        }
        LegacyData::Fortress(fortress) => match fortress.piece {
            FortressPiece::BridgeEndFiller => tag.int("Seed", fortress.self_seed),
            FortressPiece::SmallCorridorLeftTurn | FortressPiece::SmallCorridorRightTurn => tag.boolean("Chest", fortress.needs_chest),
            FortressPiece::MonsterThrone => tag.boolean("Mob", fortress.placed_spawner),
            _ => {}
        },
        LegacyData::Stronghold(stronghold) => {
            tag.string("EntryDoor", name_of(&DOORS, stronghold.entry_door));
            save_room(&stronghold.room, tag);
        }
        LegacyData::None
        | LegacyData::Shipwreck { .. }
        | LegacyData::OceanRuin { .. }
        | LegacyData::RuinedPortal { .. }
        | LegacyData::EndCity { .. }
        | LegacyData::Monument(_) => {}
    }
}

fn save_room(room: &Room, tag: &mut Writer) {
    match room {
        Room::Straight { left, right } => {
            tag.boolean("Left", *left);
            tag.boolean("Right", *right);
        }
        Room::RoomCrossing { room } => tag.int("Type", *room),
        Room::StairsDown { source } => tag.boolean("Source", *source),
        Room::FiveCrossing { left_low, left_high, right_low, right_high } => {
            tag.boolean("leftLow", *left_low);
            tag.boolean("leftHigh", *left_high);
            tag.boolean("rightLow", *right_low);
            tag.boolean("rightHigh", *right_high);
        }
        Room::ChestCorridor { has_placed_chest } => tag.boolean("Chest", *has_placed_chest),
        Room::Library { tall } => tag.boolean("Tall", *tall),
        Room::PortalRoom { has_placed_spawner } => tag.boolean("Mob", *has_placed_spawner),
        Room::FillerCorridor { steps } => tag.int("Steps", *steps),
        Room::PrisonHall | Room::LeftTurn | Room::RightTurn | Room::StraightStairsDown => {}
    }
}

fn flag(tag: &Compound, key: &str) -> bool {
    tag.boolean(key).unwrap_or(false)
}

fn int(tag: &Compound, key: &str) -> i32 {
    tag.int(key).unwrap_or(0)
}

pub fn load(kind: PieceKind, tag: &Compound) -> Option<LegacyData> {
    if let Some(piece) = fortress_piece(kind) {
        return Some(LegacyData::Fortress(FortressData {
            piece,
            self_seed: int(tag, "Seed"),
            needs_chest: flag(tag, "Chest"),
            placed_spawner: flag(tag, "Mob"),
        }));
    }
    if let Some(room) = stronghold_room(kind, tag) {
        let entry_door = value_of(&DOORS, tag.string("EntryDoor")?)?;
        return Some(LegacyData::Stronghold(StrongholdData { room, entry_door }));
    }
    Some(match kind {
        PieceKind::DesertPyramidPiece | PieceKind::JunglePyramidPiece | PieceKind::SwamplandHut => {
            let mut scattered = ScatteredData::new([int(tag, "Width"), int(tag, "Height"), int(tag, "Depth")]);
            scattered.height_position = int(tag, "HPos");
            for &(slot, key) in scattered_flags(kind) {
                scattered.placed[slot] = flag(tag, key);
            }
            LegacyData::Scattered(scattered)
        }
        PieceKind::MineShaftCorridor | PieceKind::MineShaftCrossing | PieceKind::MineShaftRoom | PieceKind::MineShaftStairs => {
            LegacyData::Mineshaft { mesa: int(tag, "MST") == 1, shaft: shaft(kind, tag) }
        }
        _ => LegacyData::None,
    })
}

fn shaft(kind: PieceKind, tag: &Compound) -> Shaft {
    match kind {
        PieceKind::MineShaftCorridor => Shaft::Corridor {
            has_rails: flag(tag, "hr"),
            spider_corridor: flag(tag, "sc"),
            has_placed_spider: flag(tag, "hps"),
            sections: int(tag, "Num"),
        },
        PieceKind::MineShaftCrossing => Shaft::Crossing {
            direction: tag.byte("D").map_or(Direction::South, |value| from_2d(i32::from(value))),
            two_floored: flag(tag, "tf"),
        },
        PieceKind::MineShaftRoom => Shaft::Room {
            entrances: tag
                .list("Entrances")
                .unwrap_or_default()
                .iter()
                .filter_map(read_box)
                .collect(),
        },
        _ => Shaft::Stairs,
    }
}

fn fortress_piece(kind: PieceKind) -> Option<FortressPiece> {
    Some(match kind {
        PieceKind::NetherFortressBridgeCrossing | PieceKind::NetherFortressStart => FortressPiece::BridgeCrossing,
        PieceKind::NetherFortressBridgeEndFiller => FortressPiece::BridgeEndFiller,
        PieceKind::NetherFortressBridgeStraight => FortressPiece::BridgeStraight,
        PieceKind::NetherFortressCastleCorridorStairs => FortressPiece::CorridorStairs,
        PieceKind::NetherFortressCastleCorridorTBalcony => FortressPiece::CorridorTBalcony,
        PieceKind::NetherFortressCastleEntrance => FortressPiece::CastleEntrance,
        PieceKind::NetherFortressCastleSmallCorridorCrossing => FortressPiece::SmallCorridorCrossing,
        PieceKind::NetherFortressCastleSmallCorridorLeftTurn => FortressPiece::SmallCorridorLeftTurn,
        PieceKind::NetherFortressCastleSmallCorridor => FortressPiece::SmallCorridor,
        PieceKind::NetherFortressCastleSmallCorridorRightTurn => FortressPiece::SmallCorridorRightTurn,
        PieceKind::NetherFortressCastleStalkRoom => FortressPiece::StalkRoom,
        PieceKind::NetherFortressMonsterThrone => FortressPiece::MonsterThrone,
        PieceKind::NetherFortressRoomCrossing => FortressPiece::RoomCrossing,
        PieceKind::NetherFortressStairsRoom => FortressPiece::StairsRoom,
        _ => return None,
    })
}

fn stronghold_room(kind: PieceKind, tag: &Compound) -> Option<Room> {
    Some(match kind {
        PieceKind::StrongholdChestCorridor => Room::ChestCorridor { has_placed_chest: flag(tag, "Chest") },
        PieceKind::StrongholdFillerCorridor => Room::FillerCorridor { steps: int(tag, "Steps") },
        PieceKind::StrongholdFiveCrossing => Room::FiveCrossing {
            left_low: flag(tag, "leftLow"),
            left_high: flag(tag, "leftHigh"),
            right_low: flag(tag, "rightLow"),
            right_high: flag(tag, "rightHigh"),
        },
        PieceKind::StrongholdLeftTurn => Room::LeftTurn,
        PieceKind::StrongholdRightTurn => Room::RightTurn,
        PieceKind::StrongholdLibrary => Room::Library { tall: flag(tag, "Tall") },
        PieceKind::StrongholdPortalRoom => Room::PortalRoom { has_placed_spawner: flag(tag, "Mob") },
        PieceKind::StrongholdPrisonHall => Room::PrisonHall,
        PieceKind::StrongholdRoomCrossing => Room::RoomCrossing { room: int(tag, "Type") },
        PieceKind::StrongholdStairsDown | PieceKind::StrongholdStart => Room::StairsDown { source: flag(tag, "Source") },
        PieceKind::StrongholdStraight => Room::Straight { left: flag(tag, "Left"), right: flag(tag, "Right") },
        PieceKind::StrongholdStraightStairsDown => Room::StraightStairsDown,
        _ => return None,
    })
}
