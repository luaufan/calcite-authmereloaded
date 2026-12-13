use calcite_brigadier::Suggestions;
use calcite_nbt::Tag;

use super::super::super::Game;
use super::super::super::component::{Component, encode};
use super::super::super::scoreboard::{Holder, NumberFormat, Objective, ReadOnlyScore, ScoreAccess, Scoreboard};
use super::super::super::text::Text;
use super::super::Ctx;
use super::super::arguments::{Operation, ScoreHolders, component, integer, operation as operation_argument, score_holders, string, style};
use super::super::list::format_list;
use super::super::message::{CommandError, Message, failure, runtime_exception};
use super::super::suggestions::{Builder, suggest_matching};
use super::{FeedbackName, HolderName, Tracker};

const TARGETS: &str = "targets";
const TARGET: &str = "target";
const OBJECTIVE: &str = "objective";
const SCORE: &str = "score";
const NAME: &str = "name";
const CONTENTS: &str = "contents";
const STYLE: &str = "style";
const TARGET_OBJECTIVE: &str = "targetObjective";
const OPERATION: &str = "operation";
const SOURCE: &str = "source";
const SOURCE_OBJECTIVE: &str = "sourceObjective";
const ILLEGAL_STATE: &str = "java.lang.IllegalStateException";
const READ_ONLY_SCORE: &str = "Cannot modify read-only score";

fn message(key: &str, args: Vec<Tag>) -> Tag {
    Text::translatable(key, args).into_tag()
}

fn formatted(objective: &Objective) -> Tag {
    encode(&objective.formatted_display_name())
}

pub fn read_only_failure(_: ReadOnlyScore) -> CommandError {
    runtime_exception(ILLEGAL_STATE, READ_ONLY_SCORE.to_owned())
}

pub fn list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let names: Vec<Tag> = game
        .scoreboard
        .tracked_players()
        .map(|name| encode(&Holder::named(name).feedback_name()))
        .collect();
    let count = names.len() as i32;
    if names.is_empty() {
        game.send_success(&context.source, || message("commands.scoreboard.players.list.empty", Vec::new()), false);
    } else {
        game.send_success(
            &context.source,
            || message("commands.scoreboard.players.list.success", vec![Tag::Int(count), format_list(names)]),
            false,
        );
    }
    Ok(count)
}

pub fn list_scores(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let holder = game.score_holder(context, TARGET)?;
    let name = encode(&holder.feedback_name());
    let entries: Vec<(Tag, i32)> = game
        .scoreboard
        .player_scores(&holder.name)
        .into_iter()
        .map(|(objective, value)| (formatted(objective), value))
        .collect();
    let count = entries.len() as i32;
    if entries.is_empty() {
        game.send_success(&context.source, || message("commands.scoreboard.players.list.entity.empty", vec![name]), false);
        return Ok(0);
    }
    game.send_success(
        &context.source,
        || message("commands.scoreboard.players.list.entity.success", vec![name, Tag::Int(count)]),
        false,
    );
    for (objective, value) in entries {
        game.send_success(
            &context.source,
            || message("commands.scoreboard.players.list.entity.entry", vec![objective, Tag::Int(value)]),
            false,
        );
    }
    Ok(count)
}

pub fn get(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let holder = game.score_holder(context, TARGET)?;
    let objective = game.objective_named(context, OBJECTIVE)?;
    let Some(score) = game.scoreboard.score(&holder.name, &objective.name) else {
        let args = vec![Tag::String(objective.name.clone()), encode(&holder.feedback_name())];
        return Err(failure("commands.scoreboard.players.get.null", args));
    };
    let value = score.value;
    let args = || vec![encode(&holder.feedback_name()), Tag::Int(value), formatted(objective)];
    game.send_success(&context.source, || message("commands.scoreboard.players.get.success", args()), false);
    Ok(value)
}

pub fn set(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let value = integer(context, SCORE);
    let mut tracker = Tracker::shown_to(game, &context.source);
    let objective = change_scores(game, context, &mut tracker, |_| value)?;
    let display = || objective_display(game, objective);
    Ok(tracker.feedback(
        game,
        context,
        false,
        |name, _| message("commands.scoreboard.players.set.success.single", vec![display(), name, Tag::Int(value)]),
        |count, _| message("commands.scoreboard.players.set.success.multiple", vec![display(), Tag::Int(count), Tag::Int(value)]),
    ))
}

pub fn add(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, 1, ("commands.scoreboard.players.add.success.single", "commands.scoreboard.players.add.success.multiple"))
}

pub fn remove(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    change(game, context, -1, ("commands.scoreboard.players.remove.success.single", "commands.scoreboard.players.remove.success.multiple"))
}

fn change(game: &mut Game, context: &Ctx, sign: i32, (single, multiple): (&str, &str)) -> Result<i32, CommandError> {
    let amount = integer(context, SCORE);
    let apply = |current: i32| if sign > 0 { current.wrapping_add(amount) } else { current.wrapping_sub(amount) };
    let mut tracker = Tracker::shown_to(game, &context.source);
    let objective = change_scores(game, context, &mut tracker, apply)?;
    let display = || objective_display(game, objective);
    Ok(tracker.feedback(
        game,
        context,
        true,
        |name, total| message(single, vec![Tag::Int(amount), display(), name, Tag::Int(total)]),
        |count, _| message(multiple, vec![Tag::Int(amount), display(), Tag::Int(count)]),
    ))
}

fn change_scores<'c>(game: &mut Game, context: &'c Ctx, tracker: &mut Tracker, apply: impl Fn(i32) -> i32) -> Result<&'c str, CommandError> {
    let mut packets = Vec::new();
    let holders = score_holders(context, TARGETS);
    if let ScoreHolders::Hidden(name) = holders {
        let serial = game.writable_objective(context, OBJECTIVE)?.serial;
        let objective = string(context, OBJECTIVE);
        let value = game.scoreboard.change_plain_score(name.key(), objective, serial, apply, &mut packets);
        tracker.track_with(|| Component::literal(name.text.clone()), value);
        game.scoreboard_packets(packets);
        return Ok(objective);
    }
    if !tracker.named()
        && !game.shows_holders(context)
        && let Some(current) = game.current_holder_name(holders, &context.source)
    {
        let name = current?;
        let serial = game.writable_objective(context, OBJECTIVE)?.serial;
        let objective = string(context, OBJECTIVE);
        let value = game.scoreboard.change_plain_score(name.key(), objective, serial, apply, &mut packets);
        tracker.track_with(|| Component::literal(name.to_string()), value);
        game.scoreboard_packets(packets);
        return Ok(objective);
    }
    let holders = game.score_holders(context, TARGETS, true)?;
    game.writable_objective(context, OBJECTIVE)?;
    let objective = string(context, OBJECTIVE);
    for holder in &holders {
        let mut score = game.scoreboard.access(holder, objective, false);
        let value = apply(score.get(&mut game.scoreboard));
        score.set(&mut game.scoreboard, value, &mut packets).map_err(read_only_failure)?;
        tracker.track_with(|| holder.feedback_name(), value);
    }
    game.scoreboard_packets(packets);
    Ok(objective)
}

pub fn reset_all(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let holders = game.score_holders(context, TARGETS, true)?;
    let mut tracker = Tracker::default();
    let mut packets = Vec::new();
    for holder in &holders {
        game.scoreboard.reset_all(&holder.name, &mut packets);
        tracker.track(holder, 1);
    }
    game.scoreboard_packets(packets);
    Ok(tracker.feedback(
        game,
        context,
        false,
        |name, _| message("commands.scoreboard.players.reset.all.single", vec![name]),
        |count, _| message("commands.scoreboard.players.reset.all.multiple", vec![Tag::Int(count)]),
    ))
}

pub fn reset(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let objective = string(context, OBJECTIVE);
    let mut tracker = Tracker::shown_to(game, &context.source);
    let mut packets = Vec::new();
    let holders = score_holders(context, TARGETS);
    if let ScoreHolders::Hidden(name) = holders {
        let serial = game.objective_named(context, OBJECTIVE)?.serial;
        game.scoreboard.reset_single(name.key(), objective, serial, &mut packets);
        tracker.track_with(|| Component::literal(name.text.clone()), 1);
    } else if !tracker.named()
        && !game.shows_holders(context)
        && let Some(current) = game.current_holder_name(holders, &context.source)
    {
        let name = current?;
        let serial = game.objective_named(context, OBJECTIVE)?.serial;
        game.scoreboard.reset_single(name.key(), objective, serial, &mut packets);
        tracker.track_with(|| Component::literal(name.to_string()), 1);
    } else {
        let holders = game.score_holders(context, TARGETS, true)?;
        let serial = game.objective_named(context, OBJECTIVE)?.serial;
        for holder in &holders {
            game.scoreboard.reset_single(holder.key(), objective, serial, &mut packets);
            tracker.track_with(|| holder.feedback_name(), 1);
        }
    }
    game.scoreboard_packets(packets);
    let display = || objective_display(game, objective);
    Ok(tracker.feedback(
        game,
        context,
        false,
        |name, _| message("commands.scoreboard.players.reset.specific.single", vec![display(), name]),
        |count, _| message("commands.scoreboard.players.reset.specific.multiple", vec![display(), Tag::Int(count)]),
    ))
}

pub fn enable(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let holders = game.score_holders(context, TARGETS, true)?;
    let objective = game.objective_named(context, OBJECTIVE)?;
    if !objective.criteria.is_trigger() {
        return Err(failure("commands.scoreboard.players.enable.invalid", Vec::new()));
    }
    let objective = objective.name.clone();
    let mut tracker = Tracker::default();
    let mut packets = Vec::new();
    for holder in &holders {
        let mut score = game.scoreboard.access(holder, &objective, false);
        if score.locked(&mut game.scoreboard) {
            score.set_locked(&mut game.scoreboard, false, &mut packets);
            tracker.track(holder, 1);
        }
    }
    game.scoreboard_packets(packets);
    if tracker.nonzero == 0 {
        return Err(failure("commands.scoreboard.players.enable.failed", Vec::new()));
    }
    let display = || objective_display(game, &objective);
    Ok(tracker.feedback(
        game,
        context,
        false,
        |name, _| message("commands.scoreboard.players.enable.success.single", vec![display(), name]),
        |count, _| message("commands.scoreboard.players.enable.success.multiple", vec![display(), Tag::Int(count)]),
    ))
}

pub fn clear_display_name(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set_score_display(game, context, false)
}

pub fn set_display_name(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set_score_display(game, context, true)
}

fn set_score_display(game: &mut Game, context: &Ctx, named: bool) -> Result<i32, CommandError> {
    let holders = game.score_holders(context, TARGETS, true)?;
    let objective = game.objective_named(context, OBJECTIVE)?.name.clone();
    let display = match named {
        true => Some(game.resolve_component(&context.source, component(context, NAME))?),
        false => None,
    };
    let mut tracker = Tracker::default();
    let mut packets = Vec::new();
    for holder in &holders {
        let mut score = game.scoreboard.access(holder, &objective, false);
        score.set_display(&mut game.scoreboard, display.clone(), &mut packets);
        tracker.track(holder, 1);
    }
    game.scoreboard_packets(packets);
    let objective = objective_display(game, &objective);
    Ok(match display {
        None => tracker.feedback(
            game,
            context,
            false,
            |name, _| message("commands.scoreboard.players.display.name.clear.success.single", vec![name, objective.clone()]),
            |count, _| {
                message("commands.scoreboard.players.display.name.clear.success.multiple", vec![Tag::Int(count), objective.clone()])
            },
        ),
        Some(display) => {
            let display = encode(&display);
            tracker.feedback(
                game,
                context,
                false,
                |name, _| {
                    message("commands.scoreboard.players.display.name.set.success.single", vec![display.clone(), name, objective.clone()])
                },
                |count, _| {
                    let args = vec![display.clone(), Tag::Int(count), objective.clone()];
                    message("commands.scoreboard.players.display.name.set.success.multiple", args)
                },
            )
        }
    })
}

pub fn clear_format(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set_format(game, context, None)
}

pub fn blank_format(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    set_format(game, context, Some(NumberFormat::Blank))
}

pub fn fixed_format(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let contents = game.resolve_component(&context.source, component(context, CONTENTS))?;
    set_format(game, context, Some(NumberFormat::Fixed(contents)))
}

pub fn styled_format(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let style = style(context, STYLE).clone();
    set_format(game, context, Some(NumberFormat::Styled(style)))
}

fn set_format(game: &mut Game, context: &Ctx, format: Option<NumberFormat>) -> Result<i32, CommandError> {
    let holders = game.score_holders(context, TARGETS, true)?;
    let objective = game.objective_named(context, OBJECTIVE)?.name.clone();
    let cleared = format.is_none();
    let mut tracker = Tracker::default();
    let mut packets = Vec::new();
    for holder in &holders {
        let mut score = game.scoreboard.access(holder, &objective, false);
        score.set_number_format(&mut game.scoreboard, format.clone(), &mut packets);
        tracker.track(holder, 1);
    }
    game.scoreboard_packets(packets);
    let objective = objective_display(game, &objective);
    let kind = if cleared { "clear" } else { "set" };
    let single = format!("commands.scoreboard.players.display.numberFormat.{kind}.success.single");
    let multiple = format!("commands.scoreboard.players.display.numberFormat.{kind}.success.multiple");
    Ok(tracker.feedback(
        game,
        context,
        false,
        |name, _| message(&single, vec![name, objective.clone()]),
        |count, _| message(&multiple, vec![Tag::Int(count), objective.clone()]),
    ))
}

pub fn operation(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let (targets, sources) = (score_holders(context, TARGETS), score_holders(context, SOURCE));
    if is_plain(targets) && is_plain(sources) && !game.shows_holders(context) {
        return plain_operation(game, context, (targets, sources));
    }
    let targets = game.score_holders(context, TARGETS, true)?;
    let target_objective = game.writable_objective(context, TARGET_OBJECTIVE)?.name.clone();
    let operation = operation_argument(context, OPERATION);
    let sources = game.score_holders(context, SOURCE, true)?;
    let source_objective = game.objective_named(context, SOURCE_OBJECTIVE)?.name.clone();
    let mut tracker = Tracker::default();
    let mut packets = Vec::new();
    let result = apply_all(game, (&targets, &target_objective), operation, (&sources, &source_objective), &mut tracker, &mut packets);
    game.scoreboard_packets(packets);
    result?;
    operation_feedback(game, context, tracker, &target_objective)
}

fn is_plain(holders: &ScoreHolders) -> bool {
    match holders {
        ScoreHolders::Hidden(_) => true,
        ScoreHolders::Selector(selector) => selector.is_current_only(),
        _ => false,
    }
}

fn plain_holder<'c>(game: &Game, holders: &'c ScoreHolders, context: &Ctx) -> Result<HolderName<'c>, CommandError> {
    match holders {
        ScoreHolders::Hidden(text) => Ok(HolderName::Hashed(text.key())),
        _ => game.current_holder_name(holders, &context.source).expect("plain holders are hidden names or the current entity"),
    }
}

fn plain_operation(game: &mut Game, context: &Ctx, (targets, sources): (&ScoreHolders, &ScoreHolders)) -> Result<i32, CommandError> {
    let target = plain_holder(game, targets, context)?;
    let target_serial = game.writable_objective(context, TARGET_OBJECTIVE)?.serial;
    let target_objective = string(context, TARGET_OBJECTIVE);
    let operation = operation_argument(context, OPERATION);
    let source = plain_holder(game, sources, context)?;
    let found = game.objective_named(context, SOURCE_OBJECTIVE)?;
    let (source_serial, source_read_only) = (found.serial, found.criteria.is_read_only());
    let source_objective = string(context, SOURCE_OBJECTIVE);
    let mut packets = Vec::new();
    let board = &mut game.scoreboard;
    let mut score = board.access_known(target.key(), None, (target_objective, target_serial, false), false);
    let mut other = board.access_known(source.key(), None, (source_objective, source_serial, source_read_only), false);
    let result = apply_one(board, (&mut score, &mut other), operation, &mut packets);
    let value = score.get(board);
    game.scoreboard_packets(packets);
    result?;
    let mut tracker = Tracker::default();
    tracker.track_with(|| Component::literal(target.to_string()), value);
    operation_feedback(game, context, tracker, target_objective)
}

fn operation_feedback<T: FeedbackName>(game: &mut Game, context: &Ctx, tracker: Tracker<T>, objective: &str) -> Result<i32, CommandError> {
    let display = || objective_display(game, objective);
    Ok(tracker.feedback(
        game,
        context,
        true,
        |name, total| message("commands.scoreboard.players.operation.success.single", vec![display(), name, Tag::Int(total)]),
        |count, _| message("commands.scoreboard.players.operation.success.multiple", vec![display(), Tag::Int(count)]),
    ))
}

fn apply_all<'a>(
    game: &mut Game,
    (targets, target_objective): (&'a [Holder], &str),
    operation: Operation,
    (sources, source_objective): (&[Holder], &str),
    tracker: &mut Tracker<&'a Holder>,
    packets: &mut Vec<Vec<u8>>,
) -> Result<(), CommandError> {
    let board = &mut game.scoreboard;
    for target in targets {
        let mut score = board.access(target, target_objective, false);
        for from in sources {
            let mut other = board.access(from, source_objective, false);
            apply_one(board, (&mut score, &mut other), operation, packets)?;
        }
        let value = score.get(board);
        tracker.track(target, value);
    }
    Ok(())
}

fn apply_one(board: &mut Scoreboard, (score, other): (&mut ScoreAccess, &mut ScoreAccess), operation: Operation, packets: &mut Vec<Vec<u8>>) -> Result<(), CommandError> {
    let (a, b) = (score.get(board), other.get(board));
    let value = match operation {
        Operation::Assign => b,
        Operation::Add => a.wrapping_add(b),
        Operation::Subtract => a.wrapping_sub(b),
        Operation::Multiply => a.wrapping_mul(b),
        Operation::Divide | Operation::Modulo if b == 0 => {
            return Err(failure("arguments.operation.div0", Vec::new()));
        }
        Operation::Divide => floor_div(a, b),
        Operation::Modulo => floor_mod(a, b),
        Operation::Min => a.min(b),
        Operation::Max => a.max(b),
        Operation::Swap => {
            score.set(board, b, packets).map_err(read_only_failure)?;
            return other.set(board, a, packets).map_err(read_only_failure);
        }
    };
    score.set(board, value, packets).map_err(read_only_failure)
}

fn floor_div(a: i32, b: i32) -> i32 {
    let quotient = a.wrapping_div(b);
    if a.wrapping_rem(b) != 0 && ((a < 0) != (b < 0)) { quotient - 1 } else { quotient }
}

fn floor_mod(a: i32, b: i32) -> i32 {
    let remainder = a.wrapping_rem(b);
    if remainder != 0 && ((remainder < 0) != (b < 0)) { remainder + b } else { remainder }
}

pub fn suggest_triggers(game: &Game, context: &Ctx, mut builder: Builder) -> Suggestions<Message> {
    let Ok(holders) = game.suggested_score_holders(context, TARGETS, true) else {
        return Suggestions::empty();
    };
    let names: Vec<&str> = game
        .scoreboard
        .objectives()
        .filter(|objective| objective.criteria.is_trigger())
        .filter(|objective| {
            holders.iter().any(|holder| {
                game.scoreboard
                    .score(&holder.name, &objective.name)
                    .is_none_or(|score| score.locked)
            })
        })
        .map(|objective| objective.name.as_str())
        .collect();
    suggest_matching(names, &mut builder);
    builder.build()
}

pub fn objective_display(game: &Game, objective: &str) -> Tag {
    game.scoreboard.objective(objective).map_or(Tag::String(String::new()), formatted)
}
