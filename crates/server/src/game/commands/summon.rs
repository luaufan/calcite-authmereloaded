use calcite_data::{entity_type_id, entity_types};
use calcite_java::mth::floor;
use calcite_java::uuid::uuid_to_string;
use calcite_nbt::{Compound, Tag};

use super::super::Game;
use super::super::entities::{StoreHost, load_tree, mob};
use super::super::shared::Shared;
use super::super::text::Text;
use super::arguments::{identifier, nbt, position};
use super::message::{CommandError, failure};
use super::message::Message;
use super::source::Sources;
use super::suggestions::{Builder, Suggester, filter_resources, tooltip};
use super::target::Target;
use super::{Ctx, Executor};
use calcite_brigadier::Suggestions;
use crate::log;

const ENTITY: &str = "entity";
const POS: &str = "pos";
const NBT: &str = "nbt";
const HORIZONTAL_LIMIT: i32 = 30_000_000;
const VERTICAL_LIMIT: i32 = 20_000_000;
const PEACEFUL: u8 = 0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("summon entity", |game, context| {
        let here = context.source.position;
        summon(game, context, here, None, true)
    }),
    ("summon entity pos", |game, context| {
        let at = position(context, POS).position(&context.source);
        summon(game, context, at, None, true)
    }),
    ("summon entity pos nbt", |game, context| {
        let at = position(context, POS).position(&context.source);
        let Tag::Compound(tag) = nbt(context, NBT) else {
            unreachable!("the nbt argument is a compound");
        };
        summon(game, context, at, Some(tag), false)
    }),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[("summon entity", suggest_summonable), ("execute summon entity", suggest_summonable)];

fn suggest_summonable(_: &Game, _: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let contents = builder.remaining_lower().to_owned();
    let summonable = entity_types().iter().filter(|definition| definition.summon);
    let mut accept = |name: &str| {
        let description = entity_types().iter().find(|definition| definition.name == name).map_or("", |definition| definition.description);
        builder.suggest_with(name, tooltip(description));
    };
    filter_resources(summonable.map(|definition| definition.name), &contents, &mut accept);
    builder.build()
}

pub fn summon_and_redirect(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let (target, _) = create_entity(game, context, context.source.position, None, true, false)?;
    Ok(game.view(target).map(|view| context.source.with_entity(target, view, &game.shared)).into_iter().collect())
}

fn summon(game: &mut Game, context: &Ctx, at: [f64; 3], tag: Option<&Compound>, finalize: bool) -> Result<i32, CommandError> {
    let named = game.shows_success(&context.source, true);
    let (_, shown) = create_entity(game, context, at, tag, finalize, named)?;
    game.send_success(
        &context.source,
        || Text::translatable("commands.summon.success", vec![shown.unwrap_or(Tag::String(String::new()))]).into_tag(),
        true,
    );
    Ok(1)
}

fn create_entity(game: &mut Game, context: &Ctx, at: [f64; 3], tag: Option<&Compound>, finalize: bool, named: bool) -> Result<(Target, Option<Tag>), CommandError> {
    let name = identifier(context, ENTITY);
    let kind = entity_type_id(name).expect("the resource argument only accepts registered entity types");
    let definition = &entity_types()[kind];
    if !definition.summon {
        return Err(failure("entity.not_summonable", vec![Tag::String(name.to_owned())]));
    }
    let [x, y, z] = at.map(floor);
    let horizontal = |value: i32| (-HORIZONTAL_LIMIT..HORIZONTAL_LIMIT).contains(&value);
    if !(-VERTICAL_LIMIT..VERTICAL_LIMIT).contains(&y) || !horizontal(x) || !horizontal(z) {
        return Err(failure("commands.summon.invalidPosition", Vec::new()));
    }
    if game.shared.difficulty() == PEACEFUL && !definition.peaceful {
        return Err(failure("commands.summon.failed.peaceful", Vec::new()));
    }
    let mut tag = tag.map(Compound::copy).unwrap_or_default();
    tag.insert("id".to_owned(), Tag::String(name.to_owned()));
    let difficulty = game.shared.difficulty();
    let shared = &mut game.shared;
    let Some(mut tree) = load_tree(kind, &tag, Some(at), &mut *shared, difficulty) else {
        return Err(failure("commands.summon.failed", Vec::new()));
    };
    for entity in &mut tree {
        game.apply_loaded_team(entity);
    }
    let level = context.source.level;
    let mut jockey = None;
    if finalize {
        let Shared { world, entity_ids, .. } = &mut game.shared;
        let mut host = StoreHost { store: &game.entities[level], ids: entity_ids, jockey: None };
        mob::finalize_spawn(&mut tree[0], world, level, mob::SpawnReason::Command, &mut host);
        jockey = host.jockey;
        game.play_copper_spawn_sound(level, &tree[0]);
    }
    if tree.iter().any(|entity| game.entities[level].has_uuid(entity.uuid)) {
        return Err(failure("commands.summon.failed.uuid", Vec::new()));
    }
    if let Some(rider) = game.seat_jockey(level, &mut tree[0], jockey) {
        tree.push(rider);
    }
    let id = tree[0].id;
    let shown = named.then(|| tree[0].display_name(game.scoreboard.team_of(&uuid_to_string(tree[0].uuid))));
    for entity in tree {
        if entity.removed {
            let name = entity.definition().name;
            log::warn(&format!("Tried to add entity {name} but it was marked as removed already"));
        } else {
            game.spawn_entity(level, entity);
        }
    }
    Ok((Target::Entity(level, id), shown))
}
