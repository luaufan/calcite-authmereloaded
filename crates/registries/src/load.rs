use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use calcite_java::json::{JsonElement, JsonError, parse_strict_all};

use crate::catalog::{RegistryData, Validator};
use crate::decode::{Decoding, TextDecoder, decode};
use crate::source::{File, KnownPack, Source, registry_folder};
use crate::value::Value;

const ROOT: &str = "minecraft:root";
const STATE_EXCEPTION: &str = "java.lang.IllegalStateException";
const JSON_SUFFIX: &str = ".json";

pub struct LoadError {
    pub registry: String,
    pub element: String,
    pub exception: Vec<String>,
}

pub struct Entry {
    pub id: String,
    pub known: Option<KnownPack>,
    pub value: Value,
}

pub struct LoadedRegistry {
    pub data: &'static RegistryData,
    pub entries: Vec<Entry>,
}

pub struct Validation<'a> {
    pub registries: &'a [LoadedRegistry],
    pub source: &'a dyn Source,
}

impl Validation<'_> {
    pub fn registry(&self, name: &str) -> Option<&LoadedRegistry> {
        self.registries.iter().find(|registry| registry.data.name == name)
    }
}

#[derive(Default)]
struct Pending {
    references: BTreeMap<&'static str, BTreeSet<String>>,
    tags: BTreeMap<&'static str, BTreeSet<String>>,
    errors: Vec<LoadError>,
}

pub fn identifier_order(left: &str, right: &str) -> Ordering {
    let split = |id: &str| match id.split_once(':') {
        Some((namespace, path)) => (path.to_owned(), namespace.to_owned()),
        None => (id.to_owned(), String::new()),
    };
    split(left).cmp(&split(right))
}

pub fn load(source: &dyn Source, registries: &'static [RegistryData], text: TextDecoder) -> Result<Vec<LoadedRegistry>, Vec<LoadError>> {
    let loading = |name: &str| registries.iter().any(|data| data.name == name);
    let tag_exists = |registry: &str, tag: &str| source.tag_exists(registry, tag);
    let decoding = Decoding { loading: &loading, tag_exists: &tag_exists, text, references: RefCell::default(), tags: RefCell::default(), logged: RefCell::default() };
    let mut pending = Pending::default();
    let loaded: Vec<LoadedRegistry> = registries.iter().map(|data| load_registry(source, data, &decoding, &mut pending)).collect();
    for registry in &loaded {
        freeze(registry, source, &mut pending);
    }
    if pending.errors.is_empty() {
        let validation = Validation { registries: &loaded, source };
        for registry in &loaded {
            validate(registry, &validation, &mut pending.errors);
        }
    }
    if pending.errors.is_empty() { Ok(loaded) } else { Err(pending.errors) }
}

fn load_registry(source: &dyn Source, data: &'static RegistryData, decoding: &Decoding, pending: &mut Pending) -> LoadedRegistry {
    let mut entries = Vec::new();
    let files: Vec<File> = source.files(registry_folder(data.name)).into_iter().filter(|file| file.id.ends_with(JSON_SUFFIX)).collect();
    let texts: Vec<&str> = files.iter().map(|file| file.text.as_deref().unwrap_or_default()).collect();
    for (file, json) in files.iter().zip(parse_strict_all(&texts)) {
        let id = file.id[..file.id.len() - JSON_SUFFIX.len()].to_owned();
        let decoded = element(data, file, json, decoding);
        for message in decoding.logged.take() {
            source.log_error(&message);
        }
        match decoded {
            Ok(value) => entries.push(Entry { id, known: file.known.clone(), value }),
            Err(cause) => {
                let mut exception = vec![format!("{STATE_EXCEPTION}: Failed to parse {id} from pack {}", file.pack)];
                exception.extend(cause);
                pending.errors.push(LoadError { registry: data.name.to_owned(), element: id, exception });
            }
        }
        let (references, tags) = decoding.take_references();
        for (registry, id) in references {
            pending.references.entry(registry).or_default().insert(id);
        }
        for (registry, tag) in tags {
            pending.tags.entry(registry).or_default().insert(tag);
        }
    }
    LoadedRegistry { data, entries }
}

fn element(data: &'static RegistryData, file: &File, json: Result<JsonElement, JsonError>, decoding: &Decoding) -> Result<Value, Vec<String>> {
    if let Err(error) = &file.text {
        return Err(vec![format!("java.io.IOException: {error}")]);
    }
    let json = json.map_err(|error| vec![error.syntax_exception(), error.cause()])?;
    decode(decoding, data.element, &json).into_result().map_err(|message| vec![format!("{STATE_EXCEPTION}: {message}")])
}

fn freeze(registry: &LoadedRegistry, source: &dyn Source, pending: &mut Pending) {
    let name = registry.data.name;
    let bound: BTreeSet<&str> = registry.entries.iter().map(|entry| entry.id.as_str()).collect();
    let mut references = pending.references.get(name).cloned().unwrap_or_default();
    references.extend(source.tag_elements(name));
    let missing = unbound(Some(&references), |id| bound.contains(id));
    if !missing.is_empty() {
        let message = format!("{STATE_EXCEPTION}: Unbound values in registry ResourceKey[{ROOT} / {name}]: [{}]", missing.join(", "));
        pending.errors.push(LoadError { registry: ROOT.to_owned(), element: name.to_owned(), exception: vec![message] });
        return;
    }
    let unbound_tags = unbound(pending.tags.get(name), |tag| source.tag_exists(name, tag));
    if !unbound_tags.is_empty() {
        let message = format!("{STATE_EXCEPTION}: Unbound tags in registry ResourceKey[{ROOT} / {name}]: [{}]", unbound_tags.join(", "));
        pending.errors.push(LoadError { registry: ROOT.to_owned(), element: name.to_owned(), exception: vec![message] });
    }
}

fn unbound(references: Option<&BTreeSet<String>>, known: impl Fn(&str) -> bool) -> Vec<String> {
    let mut missing: Vec<String> = references.into_iter().flatten().filter(|id| !known(id)).cloned().collect();
    missing.sort_by(|left, right| identifier_order(left, right));
    missing
}

fn validate(registry: &LoadedRegistry, validation: &Validation, errors: &mut Vec<LoadError>) {
    let name = registry.data.name;
    match registry.data.validator {
        Validator::None => {}
        Validator::NonEmpty if registry.entries.is_empty() => {
            let path = name.strip_prefix("minecraft:").map_or(name.to_owned(), |path| format!("minecraft:{path}"));
            let message = format!("{STATE_EXCEPTION}: Registry must be non-empty: {path}");
            errors.push(LoadError { registry: ROOT.to_owned(), element: name.to_owned(), exception: vec![message] });
        }
        Validator::NonEmpty => {}
        Validator::Custom(check) => errors.extend(check(registry, validation)),
    }
}
