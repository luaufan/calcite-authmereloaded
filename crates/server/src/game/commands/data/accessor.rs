use std::borrow::Cow;

use calcite_java::format_fixed;
use calcite_nbt::{Compound, Tag};

use super::super::Ctx;
use super::super::arguments::Value;
use super::super::blocks::loaded_block_pos;
use super::super::message::{CommandError, failure, string};
use super::super::nbt_path::NbtPath;
use super::super::target::Target;
use crate::game::Game;
use crate::game::component;
use crate::game::entities::Fields;
use crate::game::entities::untouched::{CUSTOM_NAME_KEY, Untouched};
use crate::game::entities::hanging::frame::framed_stack;
use crate::game::entities::resize::refit;
use crate::game::pretty_nbt::{Styling, pretty};
use crate::game::problem_tree;
use crate::log;
use crate::game::text::Text;
use crate::world::block_entities::{BlockEntity, Loading};
use crate::world::blocks::Pos;

const MERGE_FAILED: &str = "commands.data.merge.failed";
const DATA_LOGGER: &str = "net.minecraft.server.commands.data.EntityDataAccessor";
const BLOCK_DATA_LOGGER: &str = "net.minecraft.server.commands.data.BlockDataAccessor";
const NO_PLAYERS: &str = "commands.data.entity.invalid";
const NOT_A_BLOCK_ENTITY: &str = "commands.data.block.invalid";
const SCALE_DECIMALS: usize = 2;
const CUSTOM_DATA: &str = "data";

#[derive(Debug, Clone)]
pub enum Accessor {
    Entity(Target),
    Storage(String),
    Block { level: usize, pos: Pos },
}

fn path_fields(path: &NbtPath) -> Fields<'_> {
    path.root_key().map_or(Fields::All, Fields::Key)
}

pub fn merge_failed() -> CommandError {
    failure(MERGE_FAILED, Vec::new())
}

pub fn split(id: &str) -> (&str, &str) {
    id.split_once(':').expect("identifier arguments carry a namespace")
}

impl Game {
    pub(in super::super) fn accessor(&self, context: &Ctx, name: &str) -> Result<Accessor, CommandError> {
        match context.argument(name).map(|argument| &argument.value) {
            Some(Value::Entity(selector)) => Ok(Accessor::Entity(self.get_entity(selector, &context.source)?)),
            Some(Value::Identifier(id)) => Ok(Accessor::Storage(id.clone())),
            Some(Value::Coordinates(_)) => {
                let level = context.source.level;
                let pos = loaded_block_pos(self, context, level, name)?;
                let world = &self.shared.world.levels[level];
                match world.block_entity(pos) {
                    None if !world.block(pos).has_block_entity() => Err(failure(NOT_A_BLOCK_ENTITY, Vec::new())),
                    _ => Ok(Accessor::Block { level, pos }),
                }
            }
            other => panic!("argument {name} is {other:?}, not a data holder"),
        }
    }

    pub(in super::super) fn load_data(&mut self, accessor: &Accessor) {
        if let Accessor::Storage(id) = accessor {
            self.load_storage(id);
        }
    }

    pub(in super::super) fn data(&self, accessor: &Accessor) -> Cow<'_, Tag> {
        match accessor {
            Accessor::Entity(target) => Cow::Owned(Tag::Compound(self.target_data(*target).unwrap_or_default())),
            Accessor::Storage(id) => self.storage_data(id),
            Accessor::Block { level, pos } => Cow::Owned(Tag::Compound(self.block_data(*level, *pos))),
        }
    }

    fn custom_data_below(&self, accessor: &Accessor, path: &NbtPath) -> Option<Option<&Tag>> {
        let Accessor::Entity(Target::Entity(level, id)) = accessor else {
            return None;
        };
        if !path.starts_with_child(CUSTOM_DATA) {
            return None;
        }
        self.entities.get(*level)?.custom_tag_to_match(*id)
    }

    pub(in super::super) fn count_matching_data(&self, accessor: &Accessor, path: &NbtPath) -> usize {
        if let Some(first) = self.custom_data_below(accessor, path) {
            return path.count_matching_below_root(first);
        }
        match accessor {
            Accessor::Entity(target) => path.count_matching(&Tag::Compound(self.target_data_to_match(*target, path_fields(path)).unwrap_or_default())),
            _ => self.read_data(accessor, |data| path.count_matching(data)),
        }
    }

    pub(in super::super) fn read_data<T>(&self, accessor: &Accessor, read: impl FnOnce(&Tag) -> T) -> T {
        let Accessor::Storage(id) = accessor else {
            return read(&self.data(accessor));
        };
        let (namespace, path) = split(id);
        let storage = self.shared.world.loot.storage.lock();
        match storage.get(namespace, path) {
            Some(tag) => read(tag),
            None => read(&Tag::Compound(Compound::new())),
        }
    }

    pub(in super::super) fn read_path<T>(
        &self,
        accessor: &Accessor,
        path: &NbtPath,
        read: impl FnOnce(Vec<Cow<'_, Tag>>) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        if let Some(first) = self.custom_data_below(accessor, path) {
            let found = path.get_below_root(first)?;
            return read(found.into_iter().map(|tag| Cow::Owned(tag.into_owned().into_java_order())).collect());
        }
        let Accessor::Entity(target) = accessor else {
            return self.read_data(accessor, |data| read(path.get(data)?));
        };
        let data = Tag::Compound(self.target_data_to_match(*target, path_fields(path)).unwrap_or_default());
        let found = path.get(&data)?;
        read(found.into_iter().map(|tag| Cow::Owned(tag.into_owned().into_java_order())).collect())
    }

    pub(in super::super) fn read_path_unordered<T>(
        &self,
        accessor: &Accessor,
        path: &NbtPath,
        read: impl FnOnce(Vec<Cow<'_, Tag>>) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        if let Some(first) = self.custom_data_below(accessor, path) {
            return read(path.get_below_root(first)?);
        }
        self.read_path(accessor, path, read)
    }

    fn block_data(&self, level: usize, pos: Pos) -> Compound {
        let world = &self.shared.world.levels[level];
        match world.block_entity(pos) {
            Some(entity) => entity.save_with_full_metadata(),
            None => {
                let state = world.block(pos);
                let kind = state.block_entity_type().expect("block accessors point at block entities");
                BlockEntity::new(kind, pos, state).save_with_full_metadata()
            }
        }
    }

    pub(in crate::game) fn storage_data(&self, id: &str) -> Cow<'_, Tag> {
        let (namespace, path) = split(id);
        let stored = self.shared.world.loot.storage.lock().get(namespace, path).cloned();
        Cow::Owned(stored.unwrap_or_else(|| Tag::Compound(Compound::new())))
    }

    pub(in super::super) fn change_data(
        &mut self,
        accessor: &Accessor,
        (path, shown): (Option<&NbtPath>, bool),
        atomic: bool,
        change: impl FnOnce(&mut Tag) -> Result<i32, CommandError>,
    ) -> Result<(i32, Tag), CommandError> {
        match accessor {
            Accessor::Entity(target) => {
                let root = path.and_then(NbtPath::root_key);
                let (result, data, untouched, beside) = if atomic && path.is_some_and(|path| path.below_child(CUSTOM_DATA)) {
                    self.changed_custom_data(*target, change)?
                } else {
                    self.changed_entity_data(*target, root, change)?
                };
                if result == 0 {
                    return Err(merge_failed());
                }
                let (Target::Entity(level, id), data) = (target, data) else {
                    return Err(failure(NO_PLAYERS, Vec::new()));
                };
                if let Some(entity) = self.entities[*level].member_or_limb_mut(*id) {
                    let uuid = entity.uuid;
                    let framed = framed_stack(entity);
                    let old = entity.size();
                    let bar_name = crate::game::entities::mob::boss_bar_name(entity);
                    let marks = crate::game::entities::mob::before_merge(entity);
                    let described = entity.described_later();
                    let mut problems = crate::game::Problems::new("");
                    crate::game::entities::load_merged(entity, &data, (untouched, root.filter(|_| beside)), &mut self.shared, &mut problems);
                    entity.name_settled = root.is_some_and(|key| key != CUSTOM_NAME_KEY);
                    crate::game::entities::arrow::settle_loyalty(entity, &self.shared.world.levels[*level]);
                    if !problems.is_empty() {
                        problems.rename_root(described.text(&self.shared.world.data.level_name));
                    }
                    crate::game::entities::report_problems(DATA_LOGGER, &problems);
                    entity.uuid = uuid;
                    entity.refresh_uuid_key();
                    let team_packets = entity
                        .pending_team
                        .take()
                        .map(|team| crate::game::entities::join_loaded_team(&mut self.scoreboard, uuid, &team));
                    let cure = crate::game::entities::mob::zombie_villager::resumed_cure_event(entity);
                    let scoreboard = &self.scoreboard;
                    crate::game::entities::mob::refresh_boss_name(entity, |uuid| scoreboard.team_of(&calcite_java::uuid::uuid_to_string(uuid)));
                    let renamed = crate::game::entities::mob::renamed_boss_bar(entity, bar_name);
                    let mut effects = Vec::new();
                    crate::game::entities::mob::after_merge(entity, marks, &mut effects);
                    let position = entity.body.position;
                    refit(entity, &self.shared.world.levels[*level], old);
                    if let Some(packets) = team_packets {
                        self.scoreboard_packets(packets);
                    }
                    self.entities[*level].relocate(*id);
                    self.reprice_villager(*level, *id, None);
                    self.apply_entity_effects(*level, *id, position, effects);
                    self.settle_limb(*level, *id);
                    self.reload_frame(*level, *id, framed);
                    self.settle_merged_anger(*level, *id);
                    self.resolve_merged_raid(*level, *id);
                    self.resolve_merged_display_text(*level, *id);
                    for packet in cure.into_iter().chain(renamed) {
                        self.send_to_entity_trackers(*level, *id, &packet);
                    }
                }
                let message = self.shown_modified_message(accessor, shown);
                self.grow_loaded(*level, *id);
                Ok((result, message))
            }
            Accessor::Block { level, pos } => {
                let mut data = Tag::Compound(self.block_data(*level, *pos));
                let result = change(&mut data)?;
                if result == 0 {
                    return Err(merge_failed());
                }
                let Tag::Compound(data) = data else {
                    unreachable!("block entity data is a compound")
                };
                let world = &mut self.shared.world.levels[*level];
                let entity = world.block_entity_mut(*pos).expect("block accessors point at block entities");
                let problems = entity.load_problems(&data);
                entity.load(&data, Loading::InLevel);
                if !problems.is_empty() {
                    log::warn(&format!("[{BLOCK_DATA_LOGGER}] Serialization errors:
{}", problem_tree(&entity.problem_path(), &problems)));
                }
                world.loaded_in_level(*pos);
                world.block_entity_changed(*pos);
                world.send_block_updated(*pos);
                self.send_level_events(*level);
                Ok((result, self.shown_modified_message(accessor, shown)))
            }
            Accessor::Storage(id) => {
                self.load_storage(id);
                let (namespace, path) = split(id);
                let mut storage = self.shared.world.loot.storage.lock();
                let mut fresh = Tag::Compound(Compound::new());
                let target = storage.get_mut(namespace, path).unwrap_or(&mut fresh);
                let result = change(target)?;
                if result == 0 {
                    return Err(merge_failed());
                }
                let Tag::Compound(data) = std::mem::replace(target, Tag::Compound(Compound::new())) else {
                    unreachable!("stored data is a compound")
                };
                storage.set(namespace, path, data);
                drop(storage);
                Ok((result, self.shown_modified_message(accessor, shown)))
            }
        }
    }

    fn changed_custom_data(
        &mut self,
        target: Target,
        change: impl FnOnce(&mut Tag) -> Result<i32, CommandError>,
    ) -> Result<(i32, Compound, Untouched, bool), CommandError> {
        let Target::Entity(level, id) = target else {
            return self.changed_entity_data(target, Some(CUSTOM_DATA), change);
        };
        let entities = &mut self.entities[level];
        let untouched = entities.untouched_beside(id, CUSTOM_DATA);
        if !entities.reloads_beside(id, CUSTOM_DATA, untouched) {
            return self.changed_entity_data(target, Some(CUSTOM_DATA), change);
        }
        let Some(taken) = entities.take_custom_data(id) else {
            return self.changed_entity_data(target, Some(CUSTOM_DATA), change);
        };
        let mut partial = Compound::new();
        let kept = match taken {
            Some(Tag::Compound(data)) if !data.is_empty() => {
                partial.insert(CUSTOM_DATA.to_owned(), Tag::Compound(data.into_java_order()));
                None
            }
            other => other,
        };
        let mut partial = Tag::Compound(partial);
        let outcome = change(&mut partial);
        let Tag::Compound(mut partial) = partial else {
            unreachable!("entity data is a compound")
        };
        match outcome {
            Ok(result) if result != 0 => Ok((result, partial, untouched, true)),
            failed => {
                self.entities[level].restore_custom_data(id, partial.remove(CUSTOM_DATA).or(kept));
                failed.map(|_| (0, Compound::new(), Untouched::NONE, false))
            }
        }
    }

    fn changed_entity_data(
        &self,
        target: Target,
        root: Option<&str>,
        change: impl FnOnce(&mut Tag) -> Result<i32, CommandError>,
    ) -> Result<(i32, Compound, Untouched, bool), CommandError> {
        let partial = match (target, root) {
            (Target::Entity(level, id), Some(key)) => self.entities[level].data_to_match(id, Fields::Key(key)),
            _ => None,
        };
        let (Some(mut partial), Some(key)) = (partial, root) else {
            let mut data = Tag::Compound(self.target_data(target).unwrap_or_default());
            let result = change(&mut data)?;
            let Tag::Compound(data) = data else {
                unreachable!("entity data is a compound")
            };
            return Ok((result, data, Untouched::NONE, false));
        };
        if let Some(value) = partial.remove(key) {
            partial.insert(key.to_owned(), value.into_java_order());
        }
        let mut partial = Tag::Compound(partial);
        let result = change(&mut partial)?;
        if result == 0 {
            return Ok((0, Compound::new(), Untouched::NONE, false));
        }
        let Tag::Compound(mut partial) = partial else {
            unreachable!("entity data is a compound")
        };
        let untouched = match target {
            Target::Entity(level, id) => self.entities[level].untouched_beside(id, key),
            Target::Player(_) => Untouched::NONE,
        };
        if let Target::Entity(level, id) = target
            && self.entities[level].reloads_beside(id, key, untouched)
        {
            return Ok((result, partial, untouched, true));
        }
        let mut data = self.target_data_except(target, key, untouched).unwrap_or_default();
        match partial.remove(key) {
            Some(value) => {
                data.insert(key.to_owned(), value);
            }
            None => {
                data.remove(key);
            }
        }
        Ok((result, data, untouched, false))
    }

    fn shown_modified_message(&self, accessor: &Accessor, shown: bool) -> Tag {
        if shown { self.modified_message(accessor) } else { Tag::String(String::new()) }
    }

    pub(super) fn modified_message(&self, accessor: &Accessor) -> Tag {
        self.data_message(accessor, "modified", Vec::new(), Vec::new())
    }

    pub(super) fn query_message(&self, accessor: &Accessor, data: &Tag) -> Tag {
        self.data_message(accessor, "query", Vec::new(), vec![component::encode(&pretty(data, Styling::Rich))])
    }

    pub(super) fn scaled_message(&self, accessor: &Accessor, path: &NbtPath, scale: f64, value: i32) -> Tag {
        let after = vec![Tag::String(format_fixed(scale, SCALE_DECIMALS)), Tag::Int(value)];
        self.data_message(accessor, "get", vec![string(path.as_str())], after)
    }

    fn data_message(&self, accessor: &Accessor, what: &str, mut arguments: Vec<Tag>, after: Vec<Tag>) -> Tag {
        let (kind, holder) = match accessor {
            Accessor::Entity(target) => ("entity", vec![self.display_name_of(*target)]),
            Accessor::Storage(id) => ("storage", vec![Text::literal(id).into_tag()]),
            Accessor::Block { pos: [x, y, z], .. } => ("block", vec![Tag::Int(*x), Tag::Int(*y), Tag::Int(*z)]),
        };
        arguments.extend(holder);
        arguments.extend(after);
        Text::translatable(&format!("commands.data.{kind}.{what}"), arguments).into_tag()
    }

    pub(in crate::game) fn load_storage(&self, id: &str) {
        let (namespace, _) = split(id);
        self.shared.world.loot.storage.load(namespace);
    }
}
