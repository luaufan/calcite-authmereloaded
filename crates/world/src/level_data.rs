use std::fmt;
use std::path::Path;

use calcite_data::identifier;
use calcite_nbt::{Accounter, Compound, Tag};

use crate::nbt_file::{FileError, read_nbt_file};

pub const DATA_VERSION: i32 = calcite_data::WORLD_VERSION;
const LEVEL_FORMAT_VERSIONS: [i32; 2] = [19132, 19133];
pub(crate) const LEVEL_FORMAT_VERSION: i32 = 19133;
const SERIES: &str = "main";
const OVERWORLD: &str = "minecraft:overworld";
pub(crate) const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
const CREATIVE: i32 = 1;
const GAME_TYPES: i32 = 4;
const NORMAL: usize = 2;
const UUID_INTS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct Spawn {
    pub dimension: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Debug)]
pub struct LevelData {
    pub spawn: Spawn,
    pub hardcore: bool,
    pub difficulty_locked: bool,
    pub game_time: i64,
    pub data_packs: Option<DataPackLists>,
    pub enabled_features: Option<Vec<String>>,
    pub level_name: String,
    pub allow_commands: bool,
    pub server_brands: Vec<String>,
    pub was_modded: bool,
    pub removed_features: Vec<String>,
    pub version_history: Vec<i32>,
    pub singleplayer_uuid: Option<Vec<i32>>,
    pub initialized: bool,
    pub saved_game_type: u8,
    pub saved_difficulty: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataPackLists {
    pub enabled: Vec<String>,
    pub disabled: Vec<String>,
}

#[derive(Debug)]
pub enum LevelError {
    Missing,
    Unreadable(FileError),
    UnknownFormat(i32),
    Incompatible,
}

impl fmt::Display for LevelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelError::Missing => write!(formatter, "the world has no level.dat"),
            LevelError::Unreadable(error) => write!(formatter, "level.dat can't be read: {error}"),
            LevelError::UnknownFormat(version) => {
                write!(formatter, "Unknown data version: {version}")
            }
            LevelError::Incompatible => {
                write!(
                    formatter,
                    "This world was created by an incompatible version."
                )
            }
        }
    }
}

impl LevelData {
    pub fn singleplayer_owner(&self) -> Option<u128> {
        let uuid = self.singleplayer_uuid.as_ref()?;
        Some(uuid.iter().fold(0, |id, &part| id << 32 | u128::from(part as u32)))
    }

    pub fn readable(path: &Path) -> bool {
        matches!(read_nbt_file(path, Accounter::uncompressed_quota()), Ok(Some(_)))
    }

    pub fn load(world: &Path) -> Result<LevelData, LevelError> {
        let root = read_nbt_file(&world.join("level.dat"), Accounter::uncompressed_quota())
            .map_err(LevelError::Unreadable)?
            .ok_or(LevelError::Missing)?;
        let data = root.compound("Data").cloned().unwrap_or_default();
        let format = data.int("version").unwrap_or(0);
        if !LEVEL_FORMAT_VERSIONS.contains(&format) {
            return Err(LevelError::UnknownFormat(format));
        }
        let version = data.compound("Version");
        if version
            .and_then(|version| version.string("Series"))
            .unwrap_or(SERIES)
            != SERIES
        {
            return Err(LevelError::Incompatible);
        }
        let data = calcite_datafix::upgrade_level(data);
        let difficulty = data.compound("difficulty_settings");
        let difficulty_flag = |key: &str| {
            difficulty
                .filter(|settings| valid_difficulty(settings))
                .and_then(|settings| settings.boolean(key))
                .unwrap_or(false)
        };
        Ok(LevelData {
            spawn: data
                .compound("spawn")
                .and_then(parse_spawn)
                .unwrap_or_else(default_spawn),
            hardcore: difficulty_flag("hardcore"),
            difficulty_locked: difficulty_flag("locked"),
            game_time: data.long("Time").unwrap_or(0),
            data_packs: data.compound("DataPacks").and_then(parse_data_packs),
            enabled_features: data.get("enabled_features").and_then(string_list),
            level_name: data.string("LevelName").unwrap_or_default().to_owned(),
            allow_commands: data.boolean("allowCommands").unwrap_or(data.int("GameType") == Some(CREATIVE)),
            server_brands: unique(strings_in(data.get("ServerBrands"))),
            was_modded: data.boolean("WasModded").unwrap_or(false),
            removed_features: unique(strings_in(data.get("removed_features"))),
            version_history: match data.get("version_history") {
                Some(Tag::List(items)) => items.iter().map(|item| item.int_value().unwrap_or(-1)).collect(),
                _ => Vec::new(),
            },
            singleplayer_uuid: match data.get("singleplayer_uuid") {
                Some(Tag::IntArray(ints)) if ints.len() == UUID_INTS => Some(ints.clone()),
                _ => None,
            },
            initialized: data.boolean("initialized").unwrap_or(true),
            saved_game_type: data.int("GameType").filter(|id| (0..GAME_TYPES).contains(id)).unwrap_or(0) as u8,
            saved_difficulty: difficulty
                .filter(|settings| valid_difficulty(settings))
                .and_then(|settings| settings.string("difficulty"))
                .and_then(|name| DIFFICULTIES.iter().position(|known| *known == name))
                .unwrap_or(NORMAL) as u8,
        })
    }

    pub fn created(level_name: &str, hardcore: bool, data_packs: DataPackLists, (game_type, difficulty): (u8, u8)) -> LevelData {
        LevelData {
            spawn: default_spawn(),
            hardcore,
            difficulty_locked: false,
            game_time: 0,
            data_packs: Some(data_packs),
            enabled_features: None,
            level_name: level_name.to_owned(),
            allow_commands: false,
            server_brands: Vec::new(),
            was_modded: false,
            removed_features: Vec::new(),
            version_history: Vec::new(),
            singleplayer_uuid: None,
            initialized: false,
            saved_game_type: game_type,
            saved_difficulty: difficulty,
        }
    }
}

fn parse_data_packs(packs: &Compound) -> Option<DataPackLists> {
    Some(DataPackLists {
        enabled: string_list(packs.get("Enabled")?)?,
        disabled: string_list(packs.get("Disabled")?)?,
    })
}

fn strings_in(tag: Option<&Tag>) -> Vec<String> {
    match tag {
        Some(Tag::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                Tag::String(text) => Some(text.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    kept
}

fn string_list(tag: &Tag) -> Option<Vec<String>> {
    match tag {
        Tag::List(items) => items
            .iter()
            .map(|item| match item {
                Tag::String(text) => Some(text.clone()),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn valid_difficulty(settings: &Compound) -> bool {
    settings.string("difficulty").is_some_and(|name| DIFFICULTIES.contains(&name))
        && settings.boolean("hardcore").is_some()
        && settings.boolean("locked").is_some()
}

impl Spawn {
    pub fn to_nbt(&self) -> Compound {
        let mut out = Compound::new();
        out.insert("dimension".to_owned(), Tag::String(self.dimension.clone()));
        out.insert("pos".to_owned(), Tag::IntArray(vec![self.x, self.y, self.z]));
        out.insert("yaw".to_owned(), Tag::Float(self.yaw));
        out.insert("pitch".to_owned(), Tag::Float(self.pitch));
        out
    }
}

fn default_spawn() -> Spawn {
    Spawn {
        dimension: OVERWORLD.to_owned(),
        x: 0,
        y: 0,
        z: 0,
        yaw: 0.0,
        pitch: 0.0,
    }
}

impl Spawn {
    pub fn from_nbt(spawn: &Compound) -> Option<Spawn> {
        parse_spawn(spawn)
    }
}

fn parse_spawn(spawn: &Compound) -> Option<Spawn> {
    let dimension = identifier::parse(spawn.string("dimension")?)?;
    let position: Vec<i32> = match spawn.get("pos")? {
        Tag::IntArray(values) => values.clone(),
        Tag::List(values) => values.iter().map(Tag::int_value).collect::<Option<_>>()?,
        _ => return None,
    };
    let [x, y, z] = position.as_slice() else {
        return None;
    };
    let yaw = spawn
        .float("yaw")
        .filter(|yaw| (-180.0..=180.0).contains(yaw))?;
    let pitch = spawn
        .float("pitch")
        .filter(|pitch| (-90.0..=90.0).contains(pitch))?;
    Some(Spawn {
        dimension,
        x: *x,
        y: *y,
        z: *z,
        yaw,
        pitch,
    })
}
