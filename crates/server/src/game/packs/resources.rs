use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use calcite_data::PackFile;
use calcite_data::identifier::{valid_namespace, valid_path};
use calcite_java::{hash_map_order, string_hash};

use super::config::PACKS;
use super::filter::Filter;
use calcite_gamefiles::zip::ZipArchive;
use super::{Contents, Pack};
use crate::log;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId {
    path: String,
    namespace: String,
}

impl ResourceId {
    pub fn strip(&self, folder: &str, suffix: &str) -> Option<String> {
        let inner = self.path.strip_prefix(folder)?.strip_prefix('/')?.strip_suffix(suffix)?;
        Some(format!("{}:{inner}", self.namespace))
    }
}

impl fmt::Display for ResourceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.namespace, self.path)
    }
}

#[derive(Clone)]
enum Source {
    File(PathBuf),
    Embedded(&'static PackFile),
    Zipped(Rc<ZipArchive>, usize),
}

#[derive(Clone)]
pub struct Resource {
    pub pack: String,
    source: Source,
}

impl Resource {
    pub fn bytes(&self) -> std::io::Result<Vec<u8>> {
        match &self.source {
            Source::File(file) => fs::read(file),
            Source::Embedded(file) => file.bytes(),
            Source::Zipped(archive, index) => archive.read(&archive.entries()[*index]).map_err(std::io::Error::other),
        }
    }

    pub fn read(&self) -> std::io::Result<Cow<'static, str>> {
        match &self.source {
            Source::File(file) => fs::read(file).map(|bytes| Cow::Owned(String::from_utf8_lossy(&bytes).into_owned())),
            Source::Embedded(file) => file.text().map(Cow::Owned),
            Source::Zipped(archive, index) => archive
                .read(&archive.entries()[*index])
                .map(|bytes| Cow::Owned(String::from_utf8_lossy(&bytes).into_owned()))
                .map_err(std::io::Error::other),
        }
    }
}

enum PackFiles {
    Embedded(&'static [PackFile]),
    Folders(Vec<PathBuf>),
    Zipped { file: PathBuf, archive: Option<Rc<ZipArchive>>, prefixes: Vec<String> },
}

struct OpenPack {
    id: String,
    files: PackFiles,
    filter: Option<Filter>,
}

#[derive(Clone, Copy)]
struct Layer {
    pack: usize,
    provides: bool,
    filters: bool,
}

impl OpenPack {
    fn metadata(&self) -> Option<String> {
        match &self.files {
            PackFiles::Embedded(_) => None,
            PackFiles::Folders(roots) => {
                let root = roots.last()?;
                fs::read(root.join(&PACKS.metadata_file)).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            }
            PackFiles::Zipped { archive, .. } => {
                let archive = archive.as_ref()?;
                let bytes = archive.read(archive.entry(&PACKS.metadata_file)?).ok()?;
                Some(String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    }

    fn namespaces(&self) -> Vec<String> {
        match &self.files {
            PackFiles::Embedded(files) => {
                let mut namespaces: Vec<String> = Vec::new();
                for file in *files {
                    if namespaces.last().is_none_or(|last| last != file.namespace) {
                        namespaces.push(file.namespace.to_owned());
                    }
                }
                namespaces
            }
            PackFiles::Folders(roots) => pack_namespaces(roots),
            PackFiles::Zipped { file, archive, prefixes } => archive.as_ref().map_or_else(Vec::new, |archive| zip_namespaces(file, archive, prefixes)),
        }
    }
}

pub struct Resources {
    packs: Vec<OpenPack>,
    namespaces: Vec<(String, Vec<Layer>)>,
}

impl Resources {
    pub fn open(selected: &[&Pack], thread: Option<&str>) -> Resources {
        let mut packs: Vec<OpenPack> = selected
            .iter()
            .map(|pack| OpenPack {
                id: pack.id.clone(),
                files: match &pack.contents {
                    Contents::BuiltIn(files) => PackFiles::Embedded(files),
                    Contents::Folder { root, overlays } => PackFiles::Folders(
                        overlays
                            .iter()
                            .rev()
                            .map(|overlay| root.join(overlay))
                            .chain(std::iter::once(root.clone()))
                            .collect(),
                    ),
                    Contents::Zip { file, overlays } => PackFiles::Zipped {
                        file: file.clone(),
                        archive: open_zip(file).map(Rc::new),
                        prefixes: overlays.iter().rev().map(|overlay| format!("{overlay}/")).chain(std::iter::once(String::new())).collect(),
                    },
                },
                filter: None,
            })
            .collect();
        let mut namespaces: Vec<(String, Vec<Layer>)> = Vec::new();
        for pack in &packs {
            for namespace in pack.namespaces() {
                if !namespaces.iter().any(|(known, _)| *known == namespace) {
                    namespaces.push((namespace, Vec::new()));
                }
            }
        }
        for (index, pack) in packs.iter_mut().enumerate() {
            pack.filter = match pack.metadata().map(|text| Filter::read(&text)) {
                None | Some(Ok(None)) => None,
                Some(Ok(filter)) => filter,
                Some(Err(())) => {
                    if let Some(thread) = thread {
                        log::error_from(thread, &format!("Failed to get filter section from pack {}", pack.id));
                    }
                    None
                }
            };
            let provided = pack.namespaces();
            for (namespace, layers) in &mut namespaces {
                let provides = provided.contains(namespace);
                let filters = pack.filter.as_ref().is_some_and(|filter| filter.filters_namespace(namespace));
                if provides || filters {
                    layers.push(Layer { pack: index, provides, filters });
                }
            }
        }
        let hashes: Vec<i32> = namespaces.iter().map(|(namespace, _)| string_hash(namespace)).collect();
        let order = hash_map_order(&hashes);
        let namespaces = order.into_iter().map(|index| namespaces[index].clone()).collect();
        Resources { packs, namespaces }
    }

    pub fn list(&self, folder: &str, suffix: &str, thread: &str) -> BTreeMap<ResourceId, Resource> {
        let mut result = BTreeMap::new();
        for (namespace, layers) in &self.namespaces {
            let mut found: BTreeMap<ResourceId, Resource> = BTreeMap::new();
            for layer in layers {
                self.apply_filter(layer, &mut found);
                if layer.provides {
                    found.extend(self.list_pack(layer.pack, namespace, folder, suffix, thread));
                }
            }
            result.extend(found);
        }
        result
    }

    pub fn list_stacks(&self, folder: &str, suffix: &str, thread: &str) -> BTreeMap<ResourceId, Vec<Resource>> {
        let mut result = BTreeMap::new();
        for (namespace, layers) in &self.namespaces {
            let mut found: BTreeMap<ResourceId, Vec<Resource>> = BTreeMap::new();
            for layer in layers {
                self.apply_filter(layer, &mut found);
                if layer.provides {
                    for (id, resource) in self.list_pack(layer.pack, namespace, folder, suffix, thread) {
                        found.entry(id).or_default().push(resource);
                    }
                }
            }
            result.extend(found);
        }
        result
    }

    fn apply_filter<T>(&self, layer: &Layer, found: &mut BTreeMap<ResourceId, T>) {
        if !layer.filters {
            return;
        }
        if let Some(filter) = &self.packs[layer.pack].filter {
            found.retain(|id, _| !filter.filters_path(&id.path));
        }
    }

    fn list_pack(&self, index: usize, namespace: &str, folder: &str, suffix: &str, thread: &str) -> Vec<(ResourceId, Resource)> {
        let pack = &self.packs[index];
        let roots = match &pack.files {
            PackFiles::Embedded(files) => return embedded(&pack.id, files, namespace, folder, suffix),
            PackFiles::Zipped { archive: None, .. } => return Vec::new(),
            PackFiles::Zipped { archive: Some(archive), prefixes, .. } => {
                return zipped(&pack.id, archive, prefixes, (namespace, folder, suffix), thread);
            }
            PackFiles::Folders(roots) => roots,
        };
        let mut found: HashMap<ResourceId, Resource> = HashMap::new();
        for root in roots {
            let top = root.join(&PACKS.data_folder).join(namespace);
            let mut files = Vec::new();
            walk(&top.join(folder), &mut files);
            for file in files {
                let Some(relative) = relative_path(&top, &file) else {
                    continue;
                };
                if !valid_path(&relative) {
                    log::error_from(thread, &format!("Invalid path in pack: {namespace}:{relative}, ignoring"));
                    continue;
                }
                if !relative.ends_with(suffix) {
                    continue;
                }
                let id = ResourceId {
                    path: relative,
                    namespace: namespace.to_owned(),
                };
                found.entry(id).or_insert_with(|| Resource {
                    pack: pack.id.clone(),
                    source: Source::File(file),
                });
            }
        }
        found.into_iter().collect()
    }
}

fn embedded(pack: &str, files: &'static [PackFile], namespace: &str, folder: &str, suffix: &str) -> Vec<(ResourceId, Resource)> {
    let inside = format!("{folder}/");
    let first = files.partition_point(|file| (file.namespace, file.path) < (namespace, inside.as_str()));
    files[first..]
        .iter()
        .take_while(|file| file.namespace == namespace && file.path.starts_with(&inside))
        .filter(|file| file.path.ends_with(suffix))
        .map(|file| {
            let id = ResourceId {
                path: file.path.to_owned(),
                namespace: namespace.to_owned(),
            };
            let resource = Resource {
                pack: pack.to_owned(),
                source: Source::Embedded(file),
            };
            (id, resource)
        })
        .collect()
}

pub fn open_zip(file: &Path) -> Option<ZipArchive> {
    ZipArchive::open(file)
        .map_err(|exception| log::error(&format!("Failed to open pack {}\n{exception}", file.display())))
        .ok()
}

fn zip_namespaces(file: &Path, archive: &ZipArchive, prefixes: &[String]) -> Vec<String> {
    let mut namespaces: Vec<String> = Vec::new();
    for prefix in prefixes {
        let top = format!("{prefix}{}/", PACKS.data_folder);
        for entry in archive.entries() {
            let Some(rest) = entry.name.strip_prefix(&top) else {
                continue;
            };
            let namespace = rest.split('/').next().unwrap_or_default();
            if namespace.is_empty() {
                continue;
            }
            if !valid_namespace(namespace) {
                log::warn(&format!(
                    "Non [a-z0-9_.-] character in namespace {namespace} in pack {}, ignoring",
                    file.display()
                ));
            } else if !namespaces.iter().any(|known| known == namespace) {
                namespaces.push(namespace.to_owned());
            }
        }
    }
    namespaces
}

fn zipped(
    pack: &str,
    archive: &Rc<ZipArchive>,
    prefixes: &[String],
    (namespace, folder, suffix): (&str, &str, &str),
    thread: &str,
) -> Vec<(ResourceId, Resource)> {
    let mut found: HashMap<ResourceId, Resource> = HashMap::new();
    for prefix in prefixes {
        let root = format!("{prefix}{}/{namespace}/", PACKS.data_folder);
        let listed = format!("{root}{folder}/");
        for (index, entry) in archive.entries().iter().enumerate() {
            if entry.is_directory() || !entry.name.starts_with(&listed) {
                continue;
            }
            let path = &entry.name[root.len()..];
            if !valid_path(path) {
                log::warn_from(thread, &format!("Invalid path in datapack: {namespace}:{path}, ignoring"));
                continue;
            }
            if !path.ends_with(suffix) {
                continue;
            }
            let id = ResourceId {
                path: path.to_owned(),
                namespace: namespace.to_owned(),
            };
            found.entry(id).or_insert_with(|| Resource {
                pack: pack.to_owned(),
                source: Source::Zipped(Rc::clone(archive), index),
            });
        }
    }
    found.into_iter().collect()
}

fn relative_path(top: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(top).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&path, files),
            Ok(kind) if kind.is_file() => files.push(path),
            _ => {}
        }
    }
}

fn pack_namespaces(roots: &[PathBuf]) -> Vec<String> {
    let mut namespaces = Vec::new();
    for root in roots {
        let data = root.join(&PACKS.data_folder);
        let Ok(entries) = fs::read_dir(&data) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                log::warn(&format!(
                    "Non-directory entry {} found in namespace directory, rejecting",
                    path.display()
                ));
                continue;
            }
            let namespace = entry.file_name().to_string_lossy().into_owned();
            if !valid_namespace(&namespace) {
                log::warn(&format!(
                    "Non [a-z0-9_.-] character in namespace {namespace} in pack directory {}, ignoring",
                    data.display()
                ));
                continue;
            }
            if !namespaces.contains(&namespace) {
                namespaces.push(namespace);
            }
        }
    }
    namespaces
}
