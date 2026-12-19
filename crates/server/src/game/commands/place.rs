use calcite_brigadier::Suggestions;
use calcite_java::JavaException;
use calcite_nbt::Tag;
use calcite_worldgen::feature::{inline_feature, named_feature, place_on_any_level};
use calcite_worldgen::template::geometry::{Mirror, Rotation};

use super::super::Game;
use super::super::entities::Arrivals;
use super::super::text::Text;
use super::arguments::{self, float, identifier, integer, named};
use super::blocks::{loaded_block_pos, unloaded};
use super::message::{CommandError, Message, failure, runtime_exception, unported};
use super::suggestions::{Builder, Suggester, suggest_resources};
use super::{Ctx, Executor};
use crate::world::blocks::{Pos, UPDATE_CLIENTS};
use crate::world::structure_commands::JigsawRequest;
use calcite_structures::definition::{pool_names, structure_index};
use calcite_worldgen::names::{find, intern};
use crate::world::structure_block::template_random;
use crate::world::templates::{Loaded, TemplatePlacement};

const STRICT_FLAGS: u32 = 816;
const ILLEGAL_ARGUMENT: &str = "java.lang.IllegalArgumentException";
const MIRRORS: [Mirror; 3] = [Mirror::None, Mirror::LeftRight, Mirror::FrontBack];

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("place feature feature", |game, context| place_feature(game, context, 0)),
    ("place feature feature pos", |game, context| place_feature(game, context, 1)),
    ("place jigsaw pool target max_depth", |game, context| place_jigsaw(game, context, 0)),
    ("place jigsaw pool target max_depth position", |game, context| place_jigsaw(game, context, 1)),
    ("place structure structure", |game, context| place_structure(game, context, 0)),
    ("place structure structure pos", |game, context| place_structure(game, context, 1)),
    ("place template template", |game, context| place_template(game, context, Options::from(context, 0))),
    ("place template template pos", |game, context| place_template(game, context, Options::from(context, 1))),
    ("place template template pos rotation", |game, context| place_template(game, context, Options::from(context, 2))),
    ("place template template pos rotation mirror", |game, context| place_template(game, context, Options::from(context, 3))),
    ("place template template pos rotation mirror integrity", |game, context| place_template(game, context, Options::from(context, 4))),
    ("place template template pos rotation mirror integrity seed", |game, context| place_template(game, context, Options::from(context, 5))),
    ("place template template pos rotation mirror integrity seed strict", |game, context| place_template(game, context, Options::from(context, 6))),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[("place template template", suggest_templates)];

struct Options {
    given: usize,
    rotation: Rotation,
    mirror: Mirror,
    integrity: f32,
    seed: i32,
    strict: bool,
}

impl Options {
    fn from(context: &Ctx, given: usize) -> Options {
        Options {
            given,
            rotation: if given >= 2 { Rotation::ALL[named(context, "rotation")] } else { Rotation::None },
            mirror: if given >= 3 { MIRRORS[named(context, "mirror")] } else { Mirror::None },
            integrity: if given >= 4 { float(context, "integrity") } else { 1.0 },
            seed: if given >= 5 { integer(context, "seed") } else { 0 },
            strict: given >= 6,
        }
    }
}

fn position(game: &Game, context: &Ctx, given: usize) -> Result<Pos, CommandError> {
    position_named(game, context, given, "pos")
}

fn position_named(game: &Game, context: &Ctx, given: usize, name: &str) -> Result<Pos, CommandError> {
    if given >= 1 {
        return loaded_block_pos(game, context, context.source.level, name);
    }
    Ok(context.source.position.map(|axis| axis.floor() as i32))
}

fn check_loaded(game: &Game, level: usize, from: Pos, to: Pos) -> Result<(), CommandError> {
    let level = &game.shared.world.levels[level];
    for x in from[0] >> 4..=to[0] >> 4 {
        for z in from[2] >> 4..=to[2] >> 4 {
            if !level.has_chunk_at([x << 4, 0, z << 4]) {
                return Err(unloaded());
            }
        }
    }
    Ok(())
}

fn place_feature(game: &mut Game, context: &Ctx, given: usize) -> Result<i32, CommandError> {
    let pos = position(game, context, given)?;
    let level = context.source.level;
    let [x, y, z] = pos;
    check_loaded(game, level, [x - 16, y, z - 16], [x + 16, y, z + 16])?;
    let (feature, name) = match arguments::inline_feature(context, "feature") {
        Some(inline) => (inline_feature(inline), None),
        None => {
            let id = identifier(context, "feature");
            (named_feature(id), Some(id.to_owned()))
        }
    };
    let Some(feature) = feature else {
        return Err(failure("commands.place.feature.failed", Vec::new()));
    };
    let placed = game.shared.world.levels[level].grow_feature(|growing, random| JavaException::catching(|| place_on_any_level(feature, growing, random, pos)));
    game.send_level_events(level);
    if !placed.map_err(|thrown| runtime_exception(thrown.class, thrown.message))? {
        return Err(failure("commands.place.feature.failed", Vec::new()));
    }
    let at = [Tag::Int(x), Tag::Int(y), Tag::Int(z)];
    let (key, args) = match name {
        Some(id) => ("commands.place.feature.success", [Tag::String(id)].into_iter().chain(at).collect()),
        None => ("commands.place.feature.success.inline", at.to_vec()),
    };
    game.send_success(&context.source, || Text::translatable(key, args).into_tag(), true);
    Ok(1)
}

fn place_jigsaw(game: &mut Game, context: &Ctx, given: usize) -> Result<i32, CommandError> {
    let id = identifier(context, "pool");
    let pool = find(id).filter(|pool| pool_names().contains(pool)).expect("the pool argument names a loaded template pool");
    let target = identifier(context, "target");
    let max_depth = integer(context, "max_depth");
    let pos = position_named(game, context, given, "position")?;
    let level = context.source.level;
    check_loaded(game, level, pos, pos)?;
    if !game.shared.world.levels[level].has_worldgen() {
        return Err(unported());
    }
    let request = JigsawRequest { pool, target: intern(target), max_depth, position: pos, keep_jigsaws: false };
    let difficulty = game.shared.difficulty();
    let (world, ids, profiles) = game.shared.world_and_arrivals();
    let arrivals = Arrivals::into(&mut game.entities[level], ids, profiles, difficulty);
    let placed = world.levels[level].place_jigsaw(&request, &arrivals);
    let joined = arrivals.joined();
    game.admit_placed(level, joined);
    let Ok(thrown) = placed else {
        return Err(failure("commands.place.jigsaw.failed", Vec::new()));
    };
    game.send_level_events(level);
    thrown.map_err(|thrown| runtime_exception(thrown.class, thrown.message))?;
    let [x, y, z] = pos;
    game.send_success(&context.source, || Text::translatable("commands.place.jigsaw.success", vec![Tag::Int(x), Tag::Int(y), Tag::Int(z)]).into_tag(), true);
    Ok(1)
}

fn place_structure(game: &mut Game, context: &Ctx, given: usize) -> Result<i32, CommandError> {
    let id = identifier(context, "structure").to_owned();
    let structure = structure_index(&id).expect("the structure argument names a loaded structure");
    let pos = position(game, context, given)?;
    let level = context.source.level;
    if !game.shared.world.levels[level].has_worldgen() {
        return Err(unported());
    }
    let generated = game.shared.world.levels[level].generate_structure_anywhere(structure, pos).map_err(|exception| thrown_exception(&exception))?;
    let Some(mut start) = generated else {
        return Err(failure("commands.place.structure.failed", Vec::new()));
    };
    let bb = start.bounding_box();
    check_loaded(game, level, [bb.min_x, bb.min_y, bb.min_z], [bb.max_x, bb.max_y, bb.max_z])?;
    let difficulty = game.shared.difficulty();
    let (world, ids, profiles) = game.shared.world_and_arrivals();
    let arrivals = Arrivals::into(&mut game.entities[level], ids, profiles, difficulty);
    let placed = world.levels[level].place_structure_start(&mut start, &arrivals);
    let joined = arrivals.joined();
    game.admit_placed(level, joined);
    game.send_level_events(level);
    placed.map_err(|thrown| runtime_exception(thrown.class, thrown.message))?;
    let [x, y, z] = pos;
    let args = vec![Tag::String(id), Tag::Int(x), Tag::Int(y), Tag::Int(z)];
    game.send_success(&context.source, || Text::translatable("commands.place.structure.success", args).into_tag(), true);
    Ok(1)
}

fn place_template(game: &mut Game, context: &Ctx, options: Options) -> Result<i32, CommandError> {
    let id = identifier(context, "template").to_owned();
    let pos = position(game, context, options.given)?;
    let level = context.source.level;
    let template = game.shared.world.templates.lock().get(&id).map(Loaded::structure);
    let Some(template) = template else {
        return Err(failure("commands.place.template.invalid", vec![Tag::String(id)]));
    };
    let far: Pos = std::array::from_fn(|axis| pos[axis] + template.size[axis]);
    check_loaded(game, level, pos, far)?;
    let seed = i64::from(options.seed);
    let mut placement = TemplatePlacement {
        mirror: options.mirror,
        rotation: options.rotation,
        pivot: [0; 3],
        ignore_entities: false,
        known_shape: options.strict,
        integrity: (options.integrity < 1.0).then(|| (options.integrity, template_random(seed))),
        flags: UPDATE_CLIENTS | if options.strict { STRICT_FLAGS } else { 0 },
    };
    let mut random = template_random(seed);
    if !game.place_template(level, &id, pos, &mut placement, &mut random) {
        return Err(failure("commands.place.template.failed", Vec::new()));
    }
    game.send_level_events(level);
    let [x, y, z] = pos;
    let args = vec![Tag::String(id), Tag::Int(x), Tag::Int(y), Tag::Int(z)];
    game.send_success(&context.source, || Text::translatable("commands.place.template.success", args).into_tag(), true);
    Ok(1)
}

fn suggest_templates(game: &Game, _: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let ids = game.shared.world.templates.lock().list();
    suggest_resources(ids.iter().map(String::as_str), &mut builder, "");
    builder.build()
}

fn thrown_exception(exception: &str) -> CommandError {
    match exception.split_once(": ") {
        Some((_, message)) => runtime_exception(ILLEGAL_ARGUMENT, message.to_owned()),
        None => runtime_exception(ILLEGAL_ARGUMENT, String::new()),
    }
}
