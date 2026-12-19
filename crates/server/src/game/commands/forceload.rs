use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use super::arguments::position;
use super::message::{CommandError, failure, string};
use super::{Ctx, Executor};

const FROM: &str = "from";
const TO: &str = "to";
const POS: &str = "pos";
const MAX_CHUNKS: i64 = 256;
const WORLD_LIMIT: i32 = 30_000_000;
const OUT_OF_WORLD: &str = "argument.pos.outofworld";

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("forceload add from", add_one),
    ("forceload add from to", add_area),
    ("forceload remove from", remove_one),
    ("forceload remove from to", remove_area),
    ("forceload remove all", remove_all),
    ("forceload query", list),
    ("forceload query pos", query),
];

fn add_one(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, false, true)
}

fn add_area(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, true, true)
}

fn remove_one(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, false, false)
}

fn remove_area(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, true, false)
}

fn column(context: &Ctx, name: &str) -> [i32; 2] {
    let [x, _, z] = position(context, name).block_pos(&context.source);
    [x, z]
}

fn chunk_text((x, z): (i32, i32)) -> Tag {
    string(&format!("[{x}, {z}]"))
}

fn dimension(game: &Game, context: &Ctx) -> Tag {
    string(&game.shared.world.levels[context.source.level].name)
}

fn change(game: &mut Game, context: &Ctx, area: bool, add: bool) -> Result<i32, CommandError> {
    let from = column(context, FROM);
    let to = if area { column(context, TO) } else { from };
    let [min_x, min_z] = [from[0].min(to[0]), from[1].min(to[1])];
    let [max_x, max_z] = [from[0].max(to[0]), from[1].max(to[1])];
    if min_x < -WORLD_LIMIT || min_z < -WORLD_LIMIT || max_x >= WORLD_LIMIT || max_z >= WORLD_LIMIT {
        return Err(failure(OUT_OF_WORLD, Vec::new()));
    }
    let (min, max) = ((min_x >> 4, min_z >> 4), (max_x >> 4, max_z >> 4));
    let count = (i64::from(max.0) - i64::from(min.0) + 1) * (i64::from(max.1) - i64::from(min.1) + 1);
    if count > MAX_CHUNKS {
        return Err(failure("commands.forceload.toobig", vec![Tag::Int(MAX_CHUNKS as i32), Tag::Long(count)]));
    }
    let world = &mut game.shared.world;
    let level = context.source.level;
    let mut changed = Vec::new();
    for x in min.0..=max.0 {
        for z in min.1..=max.1 {
            if world.levels[level].chunk_map.set_forced((x, z), add) {
                changed.push((x, z));
                if add {
                    world.load_full_now(level, &[(x, z)]);
                }
            }
        }
    }
    if add && !changed.is_empty() {
        game.add_worldgen_entities(level);
        game.run_chunk_reports();
    }
    let (single, multiple, none) = if add {
        ("commands.forceload.added.single", "commands.forceload.added.multiple", "commands.forceload.added.failure")
    } else {
        ("commands.forceload.removed.single", "commands.forceload.removed.multiple", "commands.forceload.removed.failure")
    };
    let dimension = dimension(game, context);
    let message = match changed[..] {
        [] => return Err(failure(none, Vec::new())),
        [only] => Text::translatable(single, vec![chunk_text(only), dimension]),
        _ => Text::translatable(
            multiple,
            vec![Tag::Int(changed.len() as i32), dimension, chunk_text(min), chunk_text(max)],
        ),
    };
    game.send_success(&context.source, || message.into_tag(), true);
    Ok(changed.len() as i32)
}

fn remove_all(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let chunk_map = &mut game.shared.world.levels[context.source.level].chunk_map;
    for pos in chunk_map.forced() {
        chunk_map.set_forced(pos, false);
    }
    let message = Text::translatable("commands.forceload.removed.all", vec![dimension(game, context)]);
    game.send_success(&context.source, || message.into_tag(), true);
    Ok(0)
}

fn list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let forced = game.shared.world.levels[context.source.level].chunk_map.forced();
    let dimension = dimension(game, context);
    let names: Vec<String> = forced.iter().map(|(x, z)| format!("[{x}, {z}]")).collect();
    let listed = string(&names.join(", "));
    match forced.len() {
        0 => {
            let message = Text::translatable("commands.forceload.added.none", vec![dimension]);
            game.send_failure(&context.source, message.into_tag());
        }
        1 => {
            let message = Text::translatable("commands.forceload.list.single", vec![dimension, listed]);
            game.send_success(&context.source, || message.into_tag(), false);
        }
        count => {
            let message = Text::translatable("commands.forceload.list.multiple", vec![Tag::Int(count as i32), dimension, listed]);
            game.send_success(&context.source, || message.into_tag(), false);
        }
    }
    Ok(forced.len() as i32)
}

fn query(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let [x, z] = column(context, POS);
    let chunk = (x >> 4, z >> 4);
    let dimension = dimension(game, context);
    if !game.shared.world.levels[context.source.level].chunk_map.forced().contains(&chunk) {
        return Err(failure("commands.forceload.query.failure", vec![chunk_text(chunk), dimension]));
    }
    let message = Text::translatable("commands.forceload.query.success", vec![chunk_text(chunk), dimension]);
    game.send_success(&context.source, || message.into_tag(), false);
    Ok(1)
}
