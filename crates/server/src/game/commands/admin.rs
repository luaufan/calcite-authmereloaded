use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use crate::world::ChunkSave;
use super::arguments::integer;
use super::message::{CommandError, failure};
use super::{Ctx, Executor};

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("stop", stop),
    ("save-all", |game, context| save_all(game, context, ChunkSave::Autosave)),
    ("save-all flush", |game, context| save_all(game, context, ChunkSave::Flush)),
    ("save-on", |game, context| set_auto_save(game, context, true)),
    ("save-off", |game, context| set_auto_save(game, context, false)),
    ("setidletimeout minutes", set_idle_timeout),
];

fn message(key: &str, args: Vec<Tag>) -> Tag {
    Text::translatable(key, args).into_tag()
}

fn stop(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    game.send_success(&context.source, || message("commands.stop.stopping", Vec::new()), true);
    game.stopping = true;
    Ok(1)
}

fn save_all(game: &mut Game, context: &Ctx, mode: ChunkSave) -> Result<i32, CommandError> {
    game.send_success(&context.source, || message("commands.save.saving", Vec::new()), false);
    game.save_everything(mode, true, true);
    game.send_success(&context.source, || message("commands.save.success", Vec::new()), true);
    Ok(1)
}

fn set_auto_save(game: &mut Game, context: &Ctx, enable: bool) -> Result<i32, CommandError> {
    if game.no_save != enable {
        let key = if enable { "commands.save.alreadyOn" } else { "commands.save.alreadyOff" };
        return Err(failure(key, Vec::new()));
    }
    game.no_save = !enable;
    let key = if enable { "commands.save.enabled" } else { "commands.save.disabled" };
    game.send_success(&context.source, || message(key, Vec::new()), true);
    Ok(1)
}

fn set_idle_timeout(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let minutes = integer(context, "minutes");
    game.shared.properties.set_player_idle_timeout(minutes);
    if minutes > 0 {
        game.send_success(
            &context.source,
            || message("commands.setidletimeout.success", vec![Tag::Int(minutes)]),
            true,
        );
    } else {
        game.send_success(&context.source, || message("commands.setidletimeout.success.disabled", Vec::new()), true);
    }
    Ok(minutes)
}
