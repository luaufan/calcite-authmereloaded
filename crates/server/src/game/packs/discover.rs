use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use calcite_data::{feature_packs, vanilla_pack_files};
use calcite_nbt::Tag;

use super::super::text::Text;
use super::config::PACKS;
use super::features::Features;
use super::metadata::{self, Metadata};
use super::resources::open_zip;
use super::{Contents, Pack, PackSource, Position};
use crate::log;
use crate::world::validation::{Attributes, DirectoryValidator, Link, Refusal};

const VANILLA_TITLE: &str = "dataPack.vanilla.name";
const VANILLA_DESCRIPTION: &str = "dataPack.vanilla.description";
const ZIP_SUFFIX: &str = ".zip";

pub fn discover(folder: &Path, validator: &DirectoryValidator) -> BTreeMap<String, Pack> {
    let mut found = BTreeMap::new();
    let vanilla = Pack {
        id: PACKS.vanilla_id.clone(),
        title: Text::translatable(VANILLA_TITLE, Vec::new()).into_tag(),
        description: Text::translatable(VANILLA_DESCRIPTION, Vec::new()).into_tag(),
        source: PackSource::BuiltIn,
        compatible: true,
        features: Features::defaults(),
        position: Position::Bottom,
        contents: Contents::BuiltIn(vanilla_pack_files()),
    };
    found.insert(vanilla.id.clone(), vanilla);
    for feature in feature_packs() {
        if let Some(metadata) = metadata::read(feature.name, Some(feature.metadata)) {
            let pack = Pack {
                id: feature.name.to_owned(),
                title: Tag::String(feature.name.to_owned()),
                description: metadata.description,
                source: PackSource::Feature,
                compatible: metadata.compatible,
                features: metadata.features,
                position: Position::Top,
                contents: Contents::BuiltIn(&feature.files),
            };
            found.insert(pack.id.clone(), pack);
        }
    }
    if let Err(error) = discover_folder(folder, validator, &mut found) {
        log::warn(&format!("Failed to list packs in {}\n{error}", folder.display()));
    }
    found
}

enum Detected {
    Folder(PathBuf),
    Zip(PathBuf),
    NotAPack,
    Forbidden(Refusal),
}

fn detect(content: &Path, validator: &DirectoryValidator) -> std::io::Result<Detected> {
    let attributes = match Attributes::read(content) {
        Ok(attributes) => attributes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Detected::NotAPack),
        Err(error) => return Err(error),
    };
    let (target, attributes) = match validator.validate_and_resolve_link(content, &attributes)? {
        Link::Forbidden(refusal) => return Ok(Detected::Forbidden(refusal)),
        Link::Allowed(target) => {
            let attributes = Attributes::read(&target)?;
            (target, attributes)
        }
        Link::None => (content.to_owned(), attributes),
    };
    if attributes.directory {
        if let Some(refusal) = validator.validate_known_directory(&target)? {
            return Ok(Detected::Forbidden(refusal));
        }
        return Ok(if target.join(&PACKS.metadata_file).is_file() { Detected::Folder(target) } else { Detected::NotAPack });
    }
    let zipped = attributes.regular_file && target.file_name().is_some_and(|name| name.to_string_lossy().ends_with(ZIP_SUFFIX));
    Ok(if zipped { Detected::Zip(target) } else { Detected::NotAPack })
}

fn discover_folder(folder: &Path, validator: &DirectoryValidator, found: &mut BTreeMap<String, Pack>) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let content = entry.path();
        let id = format!("{}{name}", PACKS.folder_prefix);
        match detect(&content, validator) {
            Err(error) => log::warn(&format!("Failed to read properties of '{}', ignoring\n{}", content.display(), calcite_java::file_exception(&content, &error))),
            Ok(Detected::Forbidden(refusal)) => log::warn(&format!("Ignoring potential pack entry: {}", refusal.message())),
            Ok(Detected::NotAPack) => log::info(&format!("Found non-pack entry '{}', ignoring", content.display())),
            Ok(Detected::Folder(path)) => {
                let metadata_path = path.join(&PACKS.metadata_file);
                let text = match fs::read(&metadata_path) {
                    Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                    Err(error) => {
                        log::warn(&format!("Failed to read pack {id} metadata\n{error}"));
                        continue;
                    }
                };
                if let Some(metadata) = metadata::read(&id, Some(&text)) {
                    let pack = world_pack(id, name, metadata, |overlays| Contents::Folder { root: path, overlays });
                    found.insert(pack.id.clone(), pack);
                }
            }
            Ok(Detected::Zip(path)) => {
                let Ok(text) = zip_metadata(&id, &path) else {
                    continue;
                };
                if let Some(metadata) = metadata::read(&id, text.as_deref()) {
                    let pack = world_pack(id, name, metadata, |overlays| Contents::Zip { file: path, overlays });
                    found.insert(pack.id.clone(), pack);
                }
            }
        }
    }
    Ok(())
}

fn world_pack(id: String, name: String, metadata: Metadata, contents: impl FnOnce(Vec<String>) -> Contents) -> Pack {
    Pack {
        id,
        title: Tag::String(name),
        description: metadata.description,
        source: PackSource::World,
        compatible: metadata.compatible,
        features: metadata.features,
        position: Position::Top,
        contents: contents(metadata.overlays),
    }
}

fn zip_metadata(id: &str, path: &Path) -> Result<Option<String>, ()> {
    let Some(archive) = open_zip(path) else {
        return Ok(None);
    };
    let Some(entry) = archive.entry(&PACKS.metadata_file) else {
        return Ok(None);
    };
    archive
        .read(entry)
        .map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
        .map_err(|exception| log::warn(&format!("Failed to read pack {id} metadata\n{exception}")))
}
