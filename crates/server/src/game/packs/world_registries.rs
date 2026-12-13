use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use calcite_data::VERSION_ID;
use calcite_registries::{File, KnownPack, LoadedRegistry, Source, WORLD_REGISTRIES, load};

use super::config::PACKS;
use super::registry_load::RegistryErrors;
use super::tags::{build_tags_reporting, read_tags, required_elements, tags_dir};
use super::{Pack, PackSource, Resources};
use crate::log;

pub struct KnownPackNames {
    pub namespace: String,
    pub core: String,
}

pub fn known_pack(pack: &Pack, names: &KnownPackNames) -> Option<KnownPack> {
    let id = match pack.source {
        PackSource::BuiltIn => names.core.clone(),
        PackSource::Feature => pack.id.clone(),
        PackSource::World => return None,
    };
    Some(KnownPack { namespace: names.namespace.clone(), id, version: VERSION_ID.to_owned() })
}

struct PackSourceView<'r> {
    resources: &'r Resources,
    known: HashMap<String, KnownPack>,
    thread: &'r str,
    tags: RefCell<HashMap<String, BTreeSet<String>>>,
}

impl Source for PackSourceView<'_> {
    fn log_error(&self, message: &str) {
        log::error_from(self.thread, message);
    }

    fn files(&self, folder: &str) -> Vec<File> {
        self.resources
            .list(folder, &PACKS.json_suffix, self.thread)
            .into_iter()
            .filter_map(|(location, resource)| {
                let id = location.strip(folder, "")?;
                Some(File { id, known: self.known.get(&resource.pack).cloned(), text: resource.read().map(Cow::into_owned).map_err(|error| error.to_string()), pack: resource.pack })
            })
            .collect()
    }

    fn tag_elements(&self, registry: &str) -> Vec<String> {
        let (builders, _) = read_tags(self.resources, &tags_dir(registry), self.thread);
        required_elements(&builders).map(str::to_owned).collect()
    }

    fn tag_values(&self, registry: &str, tag: &str) -> Vec<String> {
        let (builders, _) = read_tags(self.resources, &tags_dir(registry), self.thread);
        build_tags_reporting(&builders, |id, _| Some(id.to_owned()), drop).remove(tag).unwrap_or_default()
    }

    fn tag_exists(&self, registry: &str, tag: &str) -> bool {
        let mut cache = self.tags.borrow_mut();
        let names = cache.entry(registry.to_owned()).or_insert_with(|| {
            let folder = tags_dir(registry);
            let listed = self.resources.list(&folder, &PACKS.json_suffix, self.thread);
            listed.keys().filter_map(|location| location.strip(&folder, &PACKS.json_suffix)).collect()
        });
        names.contains(tag)
    }
}

pub fn load_world_registries(resources: &Resources, packs: &[&Pack], names: &KnownPackNames, thread: &str) -> Result<Vec<LoadedRegistry>, RegistryErrors> {
    let known = packs.iter().filter_map(|pack| Some((pack.id.clone(), known_pack(pack, names)?))).collect();
    let view = PackSourceView { resources, known, thread, tags: RefCell::default() };
    load(&view, &WORLD_REGISTRIES, crate::game::component::registry_text).map_err(|failures| {
        let mut errors = RegistryErrors::default();
        for failure in failures {
            errors.add(&failure.registry, failure.element, failure.exception);
        }
        errors
    })
}
