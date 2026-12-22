use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use crate::generated::{REGISTRIES, SYNCHRONIZED_REGISTRIES};
use crate::network::SynchronizedRegistry;

pub struct Registry {
    pub name: &'static str,
    pub default: Option<&'static str>,
    pub entries: &'static [&'static str],
    pub(crate) sorted: &'static [usize],
}

impl Registry {
    pub fn id_of(&self, name: &str) -> Option<usize> {
        crate::memo::remembered(
            self.entries.as_ptr() as usize,
            name,
            |guess| self.entries.get(guess).is_some_and(|entry| *entry == name),
            || self.sorted.binary_search_by(|&id| self.entries[id].cmp(name)).ok().map(|position| self.sorted[position]),
        )
    }

    pub fn name_of(&self, id: usize) -> Option<&'static str> {
        self.entries.get(id).copied()
    }
}

pub fn is_networked(name: &str) -> bool {
    REGISTRIES.iter().any(|registry| registry.name == name) || SYNCHRONIZED_REGISTRIES.iter().any(|synced| synced.name == name)
}

pub fn registry(name: &str) -> Option<&'static Registry> {
    REGISTRIES.iter().find(|registry| registry.name == name)
}

pub fn particle_id(name: &str) -> i32 {
    registry("minecraft:particle_type").and_then(|types| types.id_of(name)).and_then(|id| i32::try_from(id).ok()).unwrap_or_else(|| panic!("{name} is a vanilla particle"))
}

pub fn registry_names() -> impl Iterator<Item = &'static str> {
    let unsynced = INSTALLED.get().into_iter().flat_map(|installed| installed.unsynced.iter().map(|registry| registry.name));
    REGISTRIES.iter().map(|registry| registry.name).chain(SYNCHRONIZED_REGISTRIES.iter().map(|synced| synced.name)).chain(unsynced)
}

pub fn entry_id(registry_name: &str, entry: &str) -> Option<u32> {
    match INSTALLED.get() {
        Some(installed) if installed.ids.contains_key(registry_name) => installed.ids.get(registry_name)?.get(entry).copied(),
        _ => ENTRY_IDS.get(registry_name)?.get(entry).copied(),
    }
}

pub fn synchronized_installed() -> bool {
    INSTALLED.get().is_some()
}

pub fn synchronized_registries() -> &'static [SynchronizedRegistry] {
    INSTALLED.get().map_or(&SYNCHRONIZED_REGISTRIES, |installed| &installed.registries)
}

pub fn synchronized_entries(name: &str) -> Option<&'static [&'static str]> {
    synchronized_registries().iter().find(|synced| synced.name == name).map(|synced| synced.entries)
}

fn leaked(lists: Vec<(&'static str, Vec<String>)>) -> Vec<SynchronizedRegistry> {
    lists
        .into_iter()
        .map(|(name, entries)| {
            let entries: Vec<&'static str> = entries.into_iter().map(|entry| &*entry.leak()).collect();
            SynchronizedRegistry { name, entries: entries.leak() }
        })
        .collect()
}

pub fn install_synchronized(lists: Vec<(&'static str, Vec<String>)>, unsynced: Vec<(&'static str, Vec<String>)>) {
    let registries = leaked(lists);
    let unsynced = leaked(unsynced);
    let ids = id_maps(registries.iter().chain(&unsynced).map(|registry| (registry.name, registry.entries)));
    if INSTALLED.set(Installed { registries, unsynced, ids }).is_err() {
        panic!("the world registries are installed once per process");
    }
}

struct Installed {
    registries: Vec<SynchronizedRegistry>,
    unsynced: Vec<SynchronizedRegistry>,
    ids: HashMap<&'static str, HashMap<&'static str, u32>>,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();

fn id_maps(lists: impl Iterator<Item = (&'static str, &'static [&'static str])>) -> HashMap<&'static str, HashMap<&'static str, u32>> {
    lists.map(|(name, entries)| (name, entries.iter().enumerate().map(|(id, entry)| (*entry, id as u32)).collect())).collect()
}

pub fn world_registry_entries(name: &str) -> &'static [&'static str] {
    let installed = INSTALLED.get().expect("the world registries are loaded before their entries are read");
    installed.registries.iter().chain(&installed.unsynced).find(|registry| registry.name == name).unwrap_or_else(|| panic!("{name} is a world registry")).entries
}

static ENTRY_IDS: LazyLock<HashMap<&'static str, HashMap<&'static str, u32>>> = LazyLock::new(|| {
    let built_in = REGISTRIES.iter().map(|registry| (registry.name, registry.entries));
    let synchronized = SYNCHRONIZED_REGISTRIES.iter().map(|synced| (synced.name, synced.entries));
    id_maps(built_in.chain(synchronized))
});
