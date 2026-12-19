use calcite_java::uuid::{uuid_from_string, uuid_to_string};
use calcite_nbt::{Compound, Tag};

use super::create_entity;
use super::entity::Entity;
use super::load_codecs::entity_kind;
use super::riding::mount;
use super::untouched::Untouched;
use crate::game::scoreboard::{Packets, Scoreboard};
use crate::game::value_input::Input;
use crate::game::Problems;
use crate::log;

pub const ENTITY_TYPE_LOGGER: &str = "net.minecraft.world.entity.EntityType";
const OWNER: &str = "Owner";
const MAX_OLD_OWNER_NAME: usize = 16;

pub fn join_loaded_team(scoreboard: &mut Scoreboard, uuid: u128, team: &str) -> Packets {
    let mut packets = Vec::new();
    let added = scoreboard.team(team).is_some()
        && scoreboard.add_to_team(&uuid_to_string(uuid), team, &mut packets);
    if !added {
        log::warn(&format!(
            "Unable to add entity to team \"{team}\" (that team probably doesn't exist)"
        ));
    }
    packets
}

pub trait LoadHost {
    fn next_id(&mut self) -> i32;
    fn profile_id(&mut self, name: &str) -> Option<u128>;
    fn constructs(&self) -> bool {
        false
    }
}

fn old_owner(name: &str, host: &mut dyn LoadHost) -> Option<u128> {
    if name.is_empty() || name.encode_utf16().count() > MAX_OLD_OWNER_NAME {
        return uuid_from_string(name);
    }
    host.profile_id(name)
}

pub fn load_converting(entity: &mut Entity, tag: &Compound, host: &mut dyn LoadHost, problems: &mut Problems) {
    load_merged(entity, tag, (Untouched::NONE, None), host, problems);
}

pub fn load_merged(entity: &mut Entity, tag: &Compound, (untouched, beside): (Untouched, Option<&str>), host: &mut dyn LoadHost, problems: &mut Problems) {
    match converted_owner(entity, tag, host) {
        Some(converted) => {
            Input::new(tag, problems).read(OWNER, super::load_codecs::uuid);
            entity.load_merged(&converted, untouched, beside, problems);
        }
        None => entity.load_merged(tag, untouched, beside, problems),
    }
}

fn converted_owner(root: &Entity, tag: &Compound, host: &mut dyn LoadHost) -> Option<Compound> {
    let Some(Tag::String(name)) = tag.get(OWNER) else {
        return None;
    };
    if !super::mob::state(root).is_some_and(|mob| mob.kind.converts_old_owner()) {
        return None;
    }
    let mut converted = tag.copy();
    match old_owner(name, host) {
        Some(owner) => converted.insert(OWNER.to_owned(), Tag::from_uuid(owner)),
        None => converted.remove(OWNER),
    };
    Some(converted)
}

pub fn read_kind(input: &mut Input) -> Option<usize> {
    let kind = input.read("id", entity_kind);
    if kind.is_none() {
        let id = input.string("id").unwrap_or("[invalid]");
        log::warn(&format!("Skipping Entity with id {id}"));
    }
    kind
}

pub fn report_problems(logger: &str, problems: &Problems) {
    if !problems.is_empty() {
        log::warn(&format!("[{logger}] Serialization errors:\n{}", problems.tree()));
    }
}

pub fn ids_taken(tag: &Compound) -> usize {
    1 + tag.string("id").and_then(calcite_data::entity_type_id).map_or(0, super::mob::dragon::part_count)
}

pub fn load_tree(kind: usize, tag: &Compound, at: Option<[f64; 3]>, host: &mut dyn LoadHost, difficulty: u8) -> Option<Vec<Entity>> {
    let mut problems = Problems::new("");
    let tree = load_tree_reporting(kind, tag, (at, host), &mut problems, Some(difficulty));
    report_problems(ENTITY_TYPE_LOGGER, &problems);
    tree
}

pub fn load_tree_reporting(
    kind: usize,
    tag: &Compound,
    (at, host): (Option<[f64; 3]>, &mut dyn LoadHost),
    problems: &mut Problems,
    difficulty: Option<u8>,
) -> Option<Vec<Entity>> {
    if difficulty.is_some_and(|difficulty| !crate::game::spawn_eggs::can_spawn(kind, difficulty)) {
        log::warn(&format!("Skipping Entity with id {}", tag.string("id").unwrap_or("[invalid]")));
        return None;
    }
    let mut root = create_entity(kind, host.next_id())?;
    for _ in 0..super::mob::dragon::part_count(kind) {
        host.next_id();
    }
    let constructed_head = root.body.head;
    load_converting(&mut root, tag, host, problems);
    if host.constructs() {
        root.body.head = constructed_head;
    }
    if let Some(at) = at.filter(|_| !super::mob::grows_on_load(&mut root)) {
        root.snap_to(at);
    }
    let mut tree = Vec::new();
    Input::new(tag, problems).each_child("Passengers", |input, _| {
        let Some(kind) = read_kind(input) else {
            return;
        };
        if let Some(mut riders) = load_tree_reporting(kind, input.tag, (at, &mut *host), input.problems, difficulty) {
            mount(&mut riders[0], &mut root);
            tree.append(&mut riders);
        }
    });
    tree.insert(0, root);
    Some(tree)
}
