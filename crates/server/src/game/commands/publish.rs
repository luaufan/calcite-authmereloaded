use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::{Text, copy_on_click};
use super::arguments::{boolean, integer};
use super::message::{CommandError, failure};
use super::{Ctx, Executor};

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("publish", publish_default),
    ("publish allowCommands", publish_allowing),
    ("publish allowCommands port", publish_on_port),
    ("unpublish", unpublish),
];

fn publish_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let port = game.available_port();
    publish(game, context, port, false)
}

fn publish_allowing(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let port = game.available_port();
    publish(game, context, port, boolean(context, "allowCommands"))
}

fn publish_on_port(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    publish(game, context, integer(context, "port"), boolean(context, "allowCommands"))
}

fn publish(game: &mut Game, context: &Ctx, port: i32, allow_commands: bool) -> Result<i32, CommandError> {
    let published_port = game.published_port();
    if game.shared.is_published() && published_port > -1 {
        return Err(failure("commands.publish.alreadyPublished.lan", vec![Tag::Int(published_port)]));
    }
    if !game.publish_server(allow_commands, port) {
        return Err(failure("commands.publish.failed", Vec::new()));
    }
    game.send_success(
        &context.source,
        || Text::translatable("commands.publish.started.lan", vec![copy_on_click(&port.to_string())]).into_tag(),
        true,
    );
    Ok(port)
}

fn unpublish(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    if !game.unpublish_server() {
        return Err(failure("commands.unpublish.notPublished", Vec::new()));
    }
    game.send_success(&context.source, || Text::translatable("commands.unpublish.success", Vec::new()).into_tag(), true);
    Ok(1)
}
