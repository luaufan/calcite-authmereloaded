use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use std::sync::Arc;

use calcite_nbt::Tag;

use calcite_codec::DataResult;

use crate::{ContextSource, EntityTarget, EntityText, LootReads, LootTags, PlayerQueries, SharedText};

pub type PathCheck = fn(&str) -> Result<(), String>;

#[derive(Default)]
pub struct References {
    mentioned: RefCell<BTreeMap<&'static str, BTreeSet<String>>>,
    paths: Option<PathCheck>,
    reads: Cell<LootReads>,
    local_reads: Cell<LootReads>,
    relation_depth: Cell<u8>,
    local_refers: RefCell<Vec<(String, String)>>,
    queries: RefCell<PlayerQueries>,
    texts: RefCell<Vec<SharedText>>,
    inline: bool,
    tags: LootTags,
    missing_tags: RefCell<BTreeMap<&'static str, BTreeSet<String>>>,
}

impl References {
    pub fn checking_paths(paths: PathCheck) -> References {
        References { paths: Some(paths), ..References::default() }
    }

    pub fn inline(paths: PathCheck) -> References {
        References { paths: Some(paths), inline: true, ..References::default() }
    }

    pub fn refer<'a>(&self, registry: &'static str, id: &str) -> DataResult<'a, ()> {
        self.mention(registry, id);
        self.local_refers.borrow_mut().push((registry.to_owned(), id.to_owned()));
        if !self.inline || bound(registry, id) {
            return DataResult::Success(());
        }
        let id = id.to_owned();
        DataResult::error(move || format!("Failed to get element {id} from registry {registry}"))
    }

    pub fn with_tags(self, tags: LootTags) -> References {
        References { tags, ..self }
    }

    pub fn tag_members<'a>(&self, registry: &'static str, tag: &str) -> DataResult<'a, Vec<String>> {
        let found = match self.inline {
            true => crate::loot_tag(registry, tag),
            false => self.tags.get(&(registry, tag.to_owned())).cloned(),
        };
        match found {
            Some(members) => DataResult::Success(members),
            None if self.inline => {
                let tag = tag.to_owned();
                DataResult::error(move || format!("Missing tag: '{tag}' in '{registry}'"))
            }
            None => {
                self.missing_tags.borrow_mut().entry(registry).or_default().insert(tag.to_owned());
                DataResult::Success(Vec::new())
            }
        }
    }

    pub fn missing_tags(&self, registry: &str) -> Vec<String> {
        self.missing_tags.borrow().get(registry).map(|tags| tags.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn check_path(&self, path: &str) -> Result<(), String> {
        match self.paths {
            Some(check) => check(path),
            None => Err("Calcite has not ported NBT paths outside the server yet".to_owned()),
        }
    }

    pub fn reads_data_of(&self, source: ContextSource) {
        match source {
            ContextSource::Entity(_) => {
                self.reads_entity_data();
                self.reads_components();
            }
            ContextSource::BlockEntity => self.reads_block_entity_data(),
            ContextSource::Tool => {}
        }
    }

    fn read(&self, mark: impl Fn(&mut LootReads)) {
        for cell in [&self.reads, &self.local_reads] {
            let mut reads = cell.get();
            mark(&mut reads);
            cell.set(reads);
        }
    }

    pub fn take_local(&self) -> (LootReads, Vec<(String, String)>) {
        (self.local_reads.replace(LootReads::NONE), self.local_refers.take())
    }

    pub fn reads_components(&self) {
        self.read(|reads| reads.components = true);
    }

    pub fn related<T>(&self, decode: impl FnOnce() -> T) -> T {
        let depth = self.relation_depth.get() + 1;
        self.relation_depth.set(depth);
        self.read(|reads| reads.relation_depth = reads.relation_depth.max(depth));
        let decoded = decode();
        self.relation_depth.set(depth - 1);
        decoded
    }

    pub fn reads_vehicle(&self) {
        self.read(|reads| reads.vehicle = true);
    }

    pub fn reads_tags(&self) {
        self.read(|reads| reads.tags = true);
    }

    pub fn reads_score_name(&self) {
        self.read(|reads| reads.score_name = true);
    }

    pub fn reads_entity_data(&self) {
        self.read(|reads| reads.entity_data = true);
    }

    pub fn reads_block_entity_data(&self) {
        self.read(|reads| reads.block_entity_data = true);
    }

    pub fn reads_passengers(&self) {
        self.read(|reads| reads.passengers = true);
    }

    pub fn reads_slots(&self) {
        self.read(|reads| reads.slots = true);
    }

    pub fn reads_player(&self) {
        self.read(|reads| reads.player = true);
    }

    pub fn reads_looking_at(&self) {
        self.read(|reads| reads.looking_at = true);
    }

    pub fn reads_lightning(&self) {
        self.read(|reads| reads.lightning = true);
    }

    pub fn query_stat(&self, kind: usize, value: usize) {
        self.queries.borrow_mut().stats.insert((kind, value));
    }

    pub fn query_recipe(&self, recipe: &str) {
        self.queries.borrow_mut().recipes.insert(recipe.to_owned());
    }

    pub fn query_advancement(&self, advancement: &str, criteria: Vec<String>) {
        self.queries.borrow_mut().advancements.entry(advancement.to_owned()).or_default().extend(criteria);
    }

    pub fn queries(&self) -> PlayerQueries {
        self.queries.borrow().clone()
    }

    pub fn reads_targets(&self) {
        self.read(|reads| reads.targets = true);
    }

    pub fn entity_text(&self, target: EntityTarget, lines: Box<[Tag]>) -> SharedText {
        let text = Arc::new(EntityText { target, lines });
        self.texts.borrow_mut().push(text.clone());
        text
    }

    pub fn texts(&self) -> Vec<SharedText> {
        self.texts.borrow().clone()
    }

    pub fn reads(&self) -> LootReads {
        self.reads.get()
    }

    pub fn mention(&self, registry: &'static str, id: &str) {
        self.mentioned.borrow_mut().entry(registry).or_default().insert(id.to_owned());
    }

    pub fn unbound(&self, registry: &str, bound: impl Fn(&str) -> bool) -> Vec<String> {
        self.mentioned
            .borrow()
            .get(registry)
            .map(|ids| ids.iter().filter(|id| !bound(id)).cloned().collect())
            .unwrap_or_default()
    }
}

fn bound(registry: &str, id: &str) -> bool {
    match registry {
        "minecraft:predicate" => crate::loot_predicate(id).is_some(),
        "minecraft:item_modifier" => crate::item_modifier(id).is_some(),
        "minecraft:context_int_provider" => crate::context_int_provider(id).is_some(),
        "minecraft:context_float_provider" => crate::context_float_provider(id).is_some(),
        "minecraft:slot_source" => crate::slot_source(id).is_some(),
        _ => true,
    }
}
