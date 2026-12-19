use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use calcite_data::{STABLE, VERSION_NAME, VERSION_SERIES};
use calcite_java::{hash_map_order, string_hash};
use calcite_nbt::{Compound, Tag, write_named};

use crate::level_data::{DATA_VERSION, DIFFICULTIES, LEVEL_FORMAT_VERSION, LevelData};

const FILE: &str = "level.dat";
const TEMPORARY: &str = "level.dat_saving";
const BACKUP: &str = "level.dat_old";
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;

pub struct LevelSave<'a> {
    pub brand: Option<&'a str>,
    pub game_type: u8,
    pub difficulty: u8,
    pub enabled_packs: &'a [String],
    pub disabled_packs: &'a [String],
    pub default_packs: bool,
    pub enabled_features: Option<Vec<&'a str>>,
    pub last_played: i64,
    pub singleplayer: Option<u128>,
}

impl LevelData {
    pub fn to_nbt(&self, save: &LevelSave) -> Compound {
        let mut data = Compound::new();
        let mut brands = self.server_brands.clone();
        if let Some(brand) = save.brand
            && !brands.iter().any(|known| known == brand)
        {
            brands.push(brand.to_owned());
        }
        data.insert("ServerBrands".to_owned(), strings(brands.iter().map(String::as_str)));
        data.insert("WasModded".to_owned(), Tag::Byte(i8::from(self.was_modded)));
        if !self.removed_features.is_empty() {
            let hashes: Vec<i32> = self.removed_features.iter().map(|name| string_hash(name)).collect();
            let ordered = hash_map_order(&hashes).into_iter().map(|index| self.removed_features[index].as_str());
            data.insert("removed_features".to_owned(), strings(ordered));
        }
        data.insert("Version".to_owned(), Tag::Compound(version_tag()));
        let mut history = self.version_history.clone();
        if history.last() != Some(&DATA_VERSION) {
            history.push(DATA_VERSION);
        }
        data.insert("version_history".to_owned(), Tag::List(history.into_iter().map(Tag::Int).collect()));
        data.insert("DataVersion".to_owned(), Tag::Int(DATA_VERSION));
        data.insert("GameType".to_owned(), Tag::Int(i32::from(save.game_type)));
        data.insert("spawn".to_owned(), Tag::Compound(self.spawn.to_nbt()));
        data.insert("Time".to_owned(), Tag::Long(self.game_time));
        data.insert("LastPlayed".to_owned(), Tag::Long(save.last_played));
        data.insert("LevelName".to_owned(), Tag::String(self.level_name.clone()));
        data.insert("version".to_owned(), Tag::Int(LEVEL_FORMAT_VERSION));
        data.insert("allowCommands".to_owned(), Tag::Byte(i8::from(self.allow_commands)));
        data.insert("initialized".to_owned(), Tag::Byte(i8::from(self.initialized)));
        data.insert("difficulty_settings".to_owned(), Tag::Compound(self.difficulty_settings(save.difficulty)));
        if let Some(uuid) = save.singleplayer {
            data.insert("singleplayer_uuid".to_owned(), Tag::from_uuid(uuid));
        } else if let Some(uuid) = &self.singleplayer_uuid {
            data.insert("singleplayer_uuid".to_owned(), Tag::IntArray(uuid.clone()));
        }
        if !save.default_packs {
            let mut packs = Compound::new();
            packs.insert("Enabled".to_owned(), strings(save.enabled_packs.iter().map(String::as_str)));
            packs.insert("Disabled".to_owned(), strings(save.disabled_packs.iter().map(String::as_str)));
            data.insert("DataPacks".to_owned(), Tag::Compound(packs));
        }
        if let Some(features) = &save.enabled_features {
            data.insert("enabled_features".to_owned(), strings(features.iter().copied()));
        }
        let mut root = Compound::new();
        root.insert("Data".to_owned(), Tag::Compound(data));
        root
    }

    fn difficulty_settings(&self, difficulty: u8) -> Compound {
        let mut settings = Compound::new();
        settings.insert("difficulty".to_owned(), Tag::String(DIFFICULTIES[usize::from(difficulty)].to_owned()));
        settings.insert("hardcore".to_owned(), Tag::Byte(i8::from(self.hardcore)));
        settings.insert("locked".to_owned(), Tag::Byte(i8::from(self.difficulty_locked)));
        settings
    }

    pub fn save(&self, world: &Path, save: &LevelSave) -> io::Result<()> {
        let mut raw = Vec::new();
        write_named(&self.to_nbt(save).into_java_order(), &mut raw);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw)?;
        let temporary = world.join(TEMPORARY);
        let mut file = temporary_file(&temporary)?;
        file.write_all(&encoder.finish()?)?;
        drop(file);
        let target = world.join(FILE);
        if target.exists() {
            let backup = world.join(BACKUP);
            if backup.exists() {
                fs::remove_file(&backup)?;
            }
            fs::rename(&target, &backup)?;
        }
        fs::rename(&temporary, &target)
    }
}

pub fn version_tag() -> Compound {
    let mut version = Compound::new();
    version.insert("Name".to_owned(), Tag::String(VERSION_NAME.to_owned()));
    version.insert("Id".to_owned(), Tag::Int(DATA_VERSION));
    version.insert("Snapshot".to_owned(), Tag::Byte(i8::from(!STABLE)));
    version.insert("Series".to_owned(), Tag::String(VERSION_SERIES.to_owned()));
    version
}

fn strings<'a>(items: impl Iterator<Item = &'a str>) -> Tag {
    Tag::List(items.map(|item| Tag::String(item.to_owned())).collect())
}

fn temporary_file(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
    options.open(path)
}
