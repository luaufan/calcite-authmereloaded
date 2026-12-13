use std::collections::HashSet;

use calcite_brigadier::Suggestions;
use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use super::arguments::{entity, string};
use super::list::format_sorted_names;
use super::message::{CommandError, Message, failure};
use super::scoreboard::Tracker;
use super::suggestions::{Builder, Suggester, suggest_matching};
use super::{Ctx, Executor, Target, View};

const TARGETS: &str = "targets";
const NAME: &str = "name";

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("tag targets add name", add),
    ("tag targets remove name", remove),
    ("tag targets list", list),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[("tag targets remove name", suggest_tags)];

fn suggest_tags(game: &Game, context: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    if let Ok(targets) = game.suggested_entities(entity(context, TARGETS), &context.source) {
        let mut tags: Vec<&str> = Vec::new();
        for tag in targets.iter().filter_map(|&target| game.view(target)).flat_map(View::tags) {
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        suggest_matching(tags, &mut builder);
    }
    builder.build()
}

fn message(key: &str, args: Vec<Tag>) -> Tag {
    Text::translatable(key, args).into_tag()
}

fn add(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, ["commands.tag.add.failed", "commands.tag.add.success.single", "commands.tag.add.success.multiple"], true)
}

fn remove(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, ["commands.tag.remove.failed", "commands.tag.remove.success.single", "commands.tag.remove.success.multiple"], false)
}

fn change(game: &mut Game, context: &Ctx, [failed, single, multiple]: [&'static str; 3], adding: bool) -> Result<i32, CommandError> {
    let selector = entity(context, TARGETS);
    let (current, found);
    let targets: &[Target] = match game.find_current(selector, &context.source) {
        Some(result) => {
            current = result?;
            current.as_slice()
        }
        None => {
            found = game.find_entities(selector, &context.source)?;
            &found
        }
    };
    if targets.is_empty() {
        return Err(failure("argument.entity.notfound.entity", Vec::new()));
    }
    let name = string(context, NAME);
    let mut tracker = Tracker::shown_to(game, &context.source);
    for &target in targets {
        let changed = match target {
            Target::Player(id) => game.player_mut(id).map(|player| {
                if adding { player.add_tag(name) } else { player.remove_tag(name) }
            }),
            Target::Entity(level, id) => game.entities[level].member_or_limb_mut(id).map(|entity| {
                if adding { entity.add_tag(name) } else { entity.remove_tag(name) }
            }),
        };
        if adding && changed == Some(true) {
            let id = match target {
                Target::Player(id) => game.player(id).map(|player| player.entity_id()),
                Target::Entity(_, id) => Some(id),
            };
            if let Some(id) = id {
                crate::game::entities::tag_index::note_tags(id, [name]);
            }
        }
        let Some(changed) = changed else {
            continue;
        };
        if context.source.silent {
            tracker.count_unnamed(i32::from(changed));
        } else if let Some(view) = game.view(target) {
            tracker.track_with(|| view.display_component(game), i32::from(changed));
        }
    }
    if tracker.nonzero_count() == 0 {
        return Err(failure(failed, Vec::new()));
    }
    Ok(tracker.feedback(
        game,
        context,
        false,
        |entity, _| message(single, vec![Tag::String(name.to_owned()), entity]),
        |count, _| message(multiple, vec![Tag::String(name.to_owned()), Tag::Int(count)]),
    ))
}

fn list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    let mut tracker = Tracker::default();
    let mut tags = HashSet::new();
    for target in targets {
        let Some(view) = game.view(target) else {
            continue;
        };
        let entity_tags = view.tags();
        let count = entity_tags.len() as i32;
        tags.extend(entity_tags);
        tracker.track_with(|| view.display_component(game), count);
    }
    let size = tags.len() as i32;
    if tags.is_empty() {
        tracker.report(
            game,
            context,
            false,
            false,
            |entity, _| message("commands.tag.list.single.empty", vec![entity]),
            |count, _| message("commands.tag.list.multiple.empty", vec![Tag::Int(count)]),
        );
    } else {
        let names = format_sorted_names(tags.into_iter().collect());
        tracker.report(
            game,
            context,
            false,
            false,
            |entity, _| message("commands.tag.list.single.success", vec![entity, Tag::Int(size), names.clone()]),
            |count, _| message("commands.tag.list.multiple.success", vec![Tag::Int(count), Tag::Int(size), names.clone()]),
        );
    }
    Ok(size)
}
