use calcite_brigadier::Suggestions;
use calcite_data::attributes;
use calcite_nbt::Tag;

use super::super::play::PlayListener;
use super::super::text::Text;
use super::super::{Game, Listener};
use super::arguments::{double, entity, identifier};
use super::message::{CommandError, Message, failure, string};
use super::suggestions::{Builder, Suggester, suggest_resources};
use super::{Ctx, Executor, Target as Selected, View};
use crate::game::entities::Behavior;
use crate::game::play::attributes::Attributes;

const TARGET: &str = "target";
const ATTRIBUTE: &str = "attribute";
const SCALE: &str = "scale";
const VALUE: &str = "value";
const ID: &str = "id";
const NAMESPACE: &str = "minecraft:";
const DESCRIPTION_PREFIX: &str = "attribute.name.";
const DEFAULT_SCALE: f64 = 1.0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("attribute target attribute get", get_value),
    ("attribute target attribute get scale", get_value),
    ("attribute target attribute base set value", set_base),
    ("attribute target attribute base get", get_base),
    ("attribute target attribute base get scale", get_base),
    ("attribute target attribute base reset", reset_base),
    ("attribute target attribute modifier add id value add_value", add_value),
    ("attribute target attribute modifier add id value add_multiplied_base", add_multiplied_base),
    ("attribute target attribute modifier add id value add_multiplied_total", add_multiplied_total),
    ("attribute target attribute modifier remove id", remove_modifier),
    ("attribute target attribute modifier value get id", get_modifier),
    ("attribute target attribute modifier value get id scale", get_modifier),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[
    ("attribute target attribute modifier remove id", suggest_modifiers),
    ("attribute target attribute modifier value get id", suggest_modifiers),
];

struct Target {
    selected: Selected,
    name: Tag,
    attribute: usize,
    description: Tag,
}

fn target(game: &Game, context: &Ctx) -> Result<Target, CommandError> {
    let selected = game.get_entity(entity(context, TARGET), &context.source)?;
    let name = game.display_name_of(selected);
    if !game.view(selected).is_some_and(View::is_living) {
        return Err(failure("commands.attribute.failed.entity", vec![name]));
    }
    let key = identifier(context, ATTRIBUTE);
    let path = key.strip_prefix(NAMESPACE).unwrap_or(key);
    let attribute = attribute_index(context);
    let description = Text::translatable(&format!("{DESCRIPTION_PREFIX}{path}"), Vec::new()).into_tag();
    Ok(Target {
        selected,
        name,
        attribute,
        description,
    })
}

fn attribute_index(context: &Ctx) -> usize {
    let key = identifier(context, ATTRIBUTE);
    attributes()
        .iter()
        .position(|definition| definition.name == key)
        .unwrap_or_else(|| panic!("{key} is a vanilla attribute"))
}

fn no_attribute(target: &Target) -> CommandError {
    failure(
        "commands.attribute.failed.no_attribute",
        vec![target.name.clone(), target.description.clone()],
    )
}

fn scale(context: &Ctx) -> f64 {
    context.argument(SCALE).map_or(DEFAULT_SCALE, |_| double(context, SCALE))
}

fn attributes_of(game: &Game, selected: Selected) -> Option<&Attributes> {
    match selected {
        Selected::Player(id) => game.player(id).map(PlayListener::attributes),
        Selected::Entity(level, id) => match &game.entities[level].get(id)?.behavior {
            Behavior::Mob(mob) => Some(&mob.living.attributes),
            _ => None,
        },
    }
}

fn attributes_mut<'a>(game: &'a mut Game, target: &Target) -> Option<&'a mut Attributes> {
    match target.selected {
        Selected::Player(id) => match &mut game.peers.get_mut(&id)?.listener {
            Listener::Play(player) => Some(player.attributes_mut()),
            _ => None,
        },
        Selected::Entity(level, id) => match &mut game.entities[level].get_mut(id)?.behavior {
            Behavior::Mob(mob) => Some(&mut mob.living.attributes),
            _ => None,
        },
    }
}

fn with_attribute(game: &Game, target: &Target) -> Result<(), CommandError> {
    let has = attributes_of(game, target.selected).is_some_and(|attributes| attributes.has_attribute(target.attribute));
    if has { Ok(()) } else { Err(no_attribute(target)) }
}

fn instance(game: &mut Game, target: &Target) -> Result<(), CommandError> {
    let created = attributes_mut(game, target).is_some_and(|attributes| attributes.ensure(target.attribute));
    if created { Ok(()) } else { Err(no_attribute(target)) }
}

fn change<T>(game: &mut Game, target: &Target, apply: impl FnOnce(&mut Attributes) -> T) -> T {
    apply(attributes_mut(game, target).expect("selected living entities have attributes"))
}

fn get_value(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    with_attribute(game, &target)?;
    let value = attributes_of(game, target.selected).map_or(0.0, |attributes| attributes.value(target.attribute));
    report(game, context, "commands.attribute.value.get.success", vec![target.description, target.name, Tag::Double(value)]);
    Ok((value * scale(context)) as i32)
}

fn get_base(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    with_attribute(game, &target)?;
    let value = attributes_of(game, target.selected).map_or(0.0, |attributes| attributes.base(target.attribute));
    report(game, context, "commands.attribute.base_value.get.success", vec![target.description, target.name, Tag::Double(value)]);
    Ok((value * scale(context)) as i32)
}

fn set_base(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    instance(game, &target)?;
    let value = double(context, VALUE);
    change(game, &target, |attributes| attributes.set_base(target.attribute, value));
    report(game, context, "commands.attribute.base_value.set.success", vec![target.description, target.name, Tag::Double(value)]);
    Ok(1)
}

fn reset_base(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    let reset = change(game, &target, |attributes| attributes.reset_base(target.attribute));
    if !reset {
        return Err(no_attribute(&target));
    }
    let value = attributes_of(game, target.selected).map_or(0.0, |attributes| attributes.base(target.attribute));
    report(game, context, "commands.attribute.base_value.reset.success", vec![target.description, target.name, Tag::Double(value)]);
    Ok(1)
}

fn add_value(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    add_modifier(game, context, 0)
}

fn add_multiplied_base(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    add_modifier(game, context, 1)
}

fn add_multiplied_total(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    add_modifier(game, context, 2)
}

fn add_modifier(game: &mut Game, context: &Ctx, operation: u8) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    instance(game, &target)?;
    let id = identifier(context, ID);
    let present = attributes_of(game, target.selected).is_some_and(|attributes| attributes.modifier(target.attribute, id).is_some());
    if present {
        return Err(failure(
            "commands.attribute.failed.modifier_already_present",
            vec![string(id), target.description, target.name],
        ));
    }
    let amount = double(context, VALUE);
    change(game, &target, |attributes| {
        attributes.add_permanent_modifier(target.attribute, id, amount, operation);
    });
    report(game, context, "commands.attribute.modifier.add.success", vec![literal(id), target.description, target.name]);
    Ok(1)
}

fn remove_modifier(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    instance(game, &target)?;
    let id = identifier(context, ID);
    if !change(game, &target, |attributes| attributes.remove_modifier(target.attribute, id)) {
        return Err(no_modifier(&target, id));
    }
    report(game, context, "commands.attribute.modifier.remove.success", vec![literal(id), target.description, target.name]);
    Ok(1)
}

fn get_modifier(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = target(game, context)?;
    with_attribute(game, &target)?;
    let id = identifier(context, ID);
    let Some(value) = attributes_of(game, target.selected).and_then(|attributes| attributes.modifier(target.attribute, id))
    else {
        return Err(no_modifier(&target, id));
    };
    report(
        game,
        context,
        "commands.attribute.modifier.value.get.success",
        vec![literal(id), target.description, target.name, Tag::Double(value)],
    );
    Ok((value * scale(context)) as i32)
}

fn no_modifier(target: &Target, id: &str) -> CommandError {
    failure(
        "commands.attribute.failed.no_modifier",
        vec![target.description.clone(), target.name.clone(), string(id)],
    )
}

fn report(game: &Game, context: &Ctx, key: &str, arguments: Vec<Tag>) {
    game.send_success(&context.source, || Text::translatable(key, arguments).into_tag(), false);
}

fn literal(id: &str) -> Tag {
    Text::literal(id).into_tag()
}

fn suggest_modifiers(game: &Game, context: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let Ok(found) = game.suggested_entities(entity(context, TARGET), &context.source) else {
        return builder.build();
    };
    let attribute = attribute_index(context);
    let mut ids: Vec<&str> = Vec::new();
    for selected in found {
        for id in attributes_of(game, selected).map(|attributes| attributes.modifier_ids(attribute)).unwrap_or_default() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    suggest_resources(ids.into_iter(), &mut builder, "");
    builder.build()
}
