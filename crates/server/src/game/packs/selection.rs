use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use calcite_data::identifier;
use calcite_world::{DataPackLists, LevelSave};

use super::config::PACKS;
use super::features::{Features, hash_set_order};
use super::{PackRepository, PackSource};
use crate::log;
use crate::world::validation::DirectoryValidator;

const STARTUP_THREAD: &str = "main";

pub struct Packs {
    pub repository: PackRepository,
    pub disabled: Vec<String>,
    pub features: Features,
}

impl Packs {
    pub fn configure((world_dir, validator): (&Path, DirectoryValidator), lists: Option<&DataPackLists>, features: Option<&[String]>, (init, safe): (bool, bool)) -> Packs {
        let stored = features
            .and_then(|names| {
                let parsed: Option<Vec<String>> = names.iter().map(|name| identifier::parse(name)).collect();
                let (features, unknown) = Features::from_names(parsed?.iter().map(String::as_str));
                unknown.is_empty().then_some(features)
            })
            .unwrap_or_else(Features::defaults);
        let (features, allowed) = if init { (Features::default(), Features::all()) } else { (stored, stored) };
        let (enabled, disabled) = match lists {
            Some(lists) => (lists.enabled.clone(), lists.disabled.clone()),
            None => (PACKS.default_enabled.clone(), Vec::new()),
        };
        let mut repository = PackRepository::new(world_dir, validator);
        log::as_thread(STARTUP_THREAD, || repository.reload());
        if safe {
            return Packs::safe(repository, features);
        }
        let mut selected: Vec<String> = Vec::new();
        for id in enabled {
            if repository.pack(&id).is_some() {
                if !selected.contains(&id) {
                    selected.push(id);
                }
            } else {
                log::warn_from(STARTUP_THREAD, &format!("Missing data pack {id}"));
            }
        }
        for pack in repository.available() {
            if disabled.contains(&pack.id) {
                continue;
            }
            let was_selected = selected.contains(&pack.id);
            if !was_selected && pack.source.adds_automatically() {
                if pack.features.is_subset_of(allowed) {
                    log::info_from(STARTUP_THREAD, &format!("Found new data pack {}, loading it automatically", pack.id));
                    selected.push(pack.id.clone());
                } else {
                    log::info_from(STARTUP_THREAD, &format!(
                        "Found new data pack {}, but can't load it due to missing features {}",
                        pack.id,
                        Features::missing(allowed, pack.features)
                    ));
                }
            }
            if was_selected && !pack.features.is_subset_of(allowed) {
                log::warn_from(STARTUP_THREAD, &format!(
                    "Pack {} requires features {} that are not enabled for this world, disabling pack.",
                    pack.id,
                    Features::missing(allowed, pack.features)
                ));
                selected.retain(|id| *id != pack.id);
            }
        }
        if selected.is_empty() {
            log::info_from(STARTUP_THREAD, "No datapacks selected, forcing vanilla");
            selected.push(PACKS.vanilla_id.clone());
        }
        repository.set_selected(&selected);
        enable_forced_feature_packs(&mut repository, features);
        let disabled = repository.disabled_ids();
        let features = repository.requested_features().join(features);
        Packs {
            repository,
            disabled,
            features,
        }
    }

    pub fn configure_game_test(world_dir: &Path, universe: &Path) -> (Packs, DataPackLists) {
        let mut repository = PackRepository::new(world_dir, DirectoryValidator::read(universe));
        log::as_thread(STARTUP_THREAD, || repository.reload());
        let mut enabled: Vec<String> = repository.available_ids().filter(|id| *id != PACKS.vanilla_id).map(str::to_owned).collect();
        enabled.insert(0, PACKS.vanilla_id.clone());
        let lists = DataPackLists { enabled, disabled: Vec::new() };
        let mut packs = Packs::configure((world_dir, DirectoryValidator::read(universe)), Some(&lists), None, (true, false));
        let (excluded, _) = Features::from_names(PACKS.game_test_excluded_features.iter().map(String::as_str));
        packs.features = Features::all().without(excluded);
        (packs, lists)
    }

    fn safe(mut repository: PackRepository, forced: Features) -> Packs {
        repository.set_selected(std::slice::from_ref(&PACKS.vanilla_id));
        enable_forced_feature_packs(&mut repository, forced);
        let features = repository.requested_features().join(forced);
        Packs { repository, disabled: Vec::new(), features }
    }

    pub fn discover_new(&mut self) -> Vec<String> {
        self.repository.reload();
        let mut selected = self.repository.selected_ids().to_vec();
        for id in self.repository.available_ids() {
            if !self.disabled.iter().any(|disabled| disabled == id) && !selected.iter().any(|known| known == id) {
                selected.push(id.to_owned());
            }
        }
        selected
    }

    pub fn saved_features(&self) -> Option<Vec<&'static str>> {
        (self.features != Features::defaults()).then(|| hash_set_order(&self.features.names()))
    }

    pub fn level_save<'a>(&'a self, brand: Option<&'a str>, (game_type, difficulty): (u8, u8), (default_packs, singleplayer): (bool, Option<u128>)) -> LevelSave<'a> {
        LevelSave {
            brand,
            game_type,
            difficulty,
            enabled_packs: self.repository.selected_ids(),
            disabled_packs: &self.disabled,
            default_packs,
            enabled_features: self.saved_features(),
            last_played: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64),
            singleplayer,
        }
    }

    pub fn select(&mut self, ids: &[String]) {
        self.repository.set_selected(ids);
        self.disabled = self.repository.disabled_ids();
    }
}

fn enable_forced_feature_packs(repository: &mut PackRepository, forced: Features) {
    let provided = repository.requested_features();
    let mut missing = forced.without(provided);
    if missing.is_empty() {
        return;
    }
    let mut selected = repository.selected_ids().to_vec();
    let candidates: Vec<(String, Features)> = repository
        .available()
        .filter(|pack| pack.source == PackSource::Feature)
        .map(|pack| (pack.id.clone(), pack.features))
        .collect();
    for (id, features) in candidates {
        if missing.is_empty() {
            break;
        }
        if !features.is_empty() && features.intersects(missing) && features.is_subset_of(forced) {
            if selected.contains(&id) {
                panic!("Tried to force '{id}', but it was already enabled");
            }
            selected.push(id.clone());
            log::info_from(STARTUP_THREAD, &format!("Found feature pack ('{id}') for requested feature, forcing to enabled"));
            missing = missing.without(features);
        }
    }
    repository.set_selected(&selected);
}
