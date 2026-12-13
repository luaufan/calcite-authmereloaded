mod objectives;
mod players;

pub use players::read_only_failure;

use std::ops::Deref;

use calcite_brigadier::Suggestions;
use calcite_java::uuid::{UuidKey, uuid_from_string};
use calcite_nbt::Tag;

use super::super::Game;
use super::super::component::{Component, encode};
use super::super::scoreboard::{Holder, Key, Objective, Packets};
use super::arguments::{ScoreHolders, score_holders};
use super::message::{CommandError, Message, failure, string};
use super::suggestions::{Builder, Suggester, entity_suggestions};
use super::source::CommandSource;
use super::{Ctx, Executor};
use super::{Target, View};

const NOT_FOUND: &str = "arguments.objective.notFound";
const READ_ONLY: &str = "arguments.objective.readonly";
const NO_ENTITIES: &str = "argument.entity.notfound.entity";
const NO_HOLDERS: &str = "argument.scoreHolder.empty";

type EntitySearch = fn(&Game, &super::selector::EntitySelector, &CommandSource) -> Result<Vec<Target>, CommandError>;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("scoreboard objectives list", objectives::list),
    ("scoreboard objectives add objective criteria", objectives::add),
    ("scoreboard objectives add objective criteria displayName", objectives::add),
    ("scoreboard objectives modify objective displayname displayName", objectives::set_display_name),
    ("scoreboard objectives modify objective rendertype integer", objectives::render_integer),
    ("scoreboard objectives modify objective rendertype hearts", objectives::render_hearts),
    ("scoreboard objectives modify objective displayautoupdate value", objectives::set_auto_update),
    ("scoreboard objectives modify objective numberformat", objectives::clear_format),
    ("scoreboard objectives modify objective numberformat blank", objectives::blank_format),
    ("scoreboard objectives modify objective numberformat fixed contents", objectives::fixed_format),
    ("scoreboard objectives modify objective numberformat styled style", objectives::styled_format),
    ("scoreboard objectives remove objective", objectives::remove),
    ("scoreboard objectives setdisplay slot", objectives::clear_display),
    ("scoreboard objectives setdisplay slot objective", objectives::set_display),
    ("scoreboard players list", players::list),
    ("scoreboard players list target", players::list_scores),
    ("scoreboard players set targets objective score", players::set),
    ("scoreboard players get target objective", players::get),
    ("scoreboard players add targets objective score", players::add),
    ("scoreboard players remove targets objective score", players::remove),
    ("scoreboard players reset targets", players::reset_all),
    ("scoreboard players reset targets objective", players::reset),
    ("scoreboard players enable targets objective", players::enable),
    ("scoreboard players display name targets objective", players::clear_display_name),
    ("scoreboard players display name targets objective name", players::set_display_name),
    ("scoreboard players display numberformat targets objective", players::clear_format),
    ("scoreboard players display numberformat targets objective blank", players::blank_format),
    ("scoreboard players display numberformat targets objective fixed contents", players::fixed_format),
    ("scoreboard players display numberformat targets objective styled style", players::styled_format),
    (
        "scoreboard players operation targets targetObjective operation source sourceObjective",
        players::operation,
    ),
];

pub const SUGGESTERS: &[(&str, Suggester)] = &[
    ("scoreboard players list target", suggest_holders),
    ("scoreboard players set targets", suggest_holders),
    ("scoreboard players get target", suggest_holders),
    ("scoreboard players add targets", suggest_holders),
    ("scoreboard players remove targets", suggest_holders),
    ("scoreboard players reset targets", suggest_holders),
    ("scoreboard players enable targets", suggest_holders),
    ("scoreboard players enable targets objective", players::suggest_triggers),
    ("scoreboard players display name targets", suggest_holders),
    ("scoreboard players display numberformat targets", suggest_holders),
    ("scoreboard players operation targets", suggest_holders),
    ("scoreboard players operation targets targetObjective operation source", suggest_holders),
];

pub fn suggest_holders(game: &Game, context: &Ctx, builder: Builder) -> Suggestions<Message> {
    entity_suggestions(game, &context.source, builder)
}

impl Game {
    pub(in crate::game) fn scoreboard_packets(&self, packets: Packets) {
        for packet in packets {
            self.broadcast(&packet);
        }
    }

    pub(in crate::game) fn objective_named(&self, context: &Ctx, name: &str) -> Result<&Objective, CommandError> {
        let name = super::arguments::objective_name(context, name);
        self.scoreboard
            .objective_remembered(name)
            .ok_or_else(|| failure(NOT_FOUND, vec![string(&name.text)]))
    }

    pub(in crate::game) fn writable_objective(&self, context: &Ctx, name: &str) -> Result<&Objective, CommandError> {
        let objective = self.objective_named(context, name)?;
        if objective.criteria.is_read_only() {
            return Err(failure(READ_ONLY, vec![string(&objective.name)]));
        }
        Ok(objective)
    }

    pub(in crate::game) fn score_holders(&self, context: &Ctx, name: &str, tracked_wildcard: bool) -> Result<Vec<Holder>, CommandError> {
        self.holders_found_by(context, name, tracked_wildcard, Game::find_entities)
    }

    pub(in crate::game) fn suggested_score_holders(&self, context: &Ctx, name: &str, tracked_wildcard: bool) -> Result<Vec<Holder>, CommandError> {
        self.holders_found_by(context, name, tracked_wildcard, Game::suggested_entities)
    }

    fn holders_found_by(&self, context: &Ctx, name: &str, tracked_wildcard: bool, search: EntitySearch) -> Result<Vec<Holder>, CommandError> {
        let shown = self.shows_holders(context);
        let holder_of = |target| if shown { self.holder_of(target) } else { self.bare_holder_of(target) };
        let holders = match score_holders(context, name) {
            ScoreHolders::Selector(selector) => {
                let entities = search(self, selector, &context.source)?;
                if entities.is_empty() {
                    return Err(failure(NO_ENTITIES, Vec::new()));
                }
                entities.into_iter().filter_map(holder_of).collect()
            }
            ScoreHolders::Wildcard => {
                let tracked: Vec<Holder> = if tracked_wildcard {
                    self.scoreboard.tracked_players().map(Holder::named).collect()
                } else {
                    Vec::new()
                };
                if tracked.is_empty() {
                    return Err(failure(NO_HOLDERS, Vec::new()));
                }
                tracked
            }
            ScoreHolders::Hidden(text) => vec![Holder::named(&text.text)],
            ScoreHolders::Uuid(text, uuid) => {
                let found = self.target_by_uuid(*uuid).and_then(holder_of);
                vec![found.unwrap_or_else(|| Holder::named(text))]
            }
            ScoreHolders::Name(text) => {
                let found = self.player_by_name(text).and_then(|id| holder_of(Target::Player(id)));
                vec![found.unwrap_or_else(|| Holder::named(text))]
            }
        };
        if holders.is_empty() {
            return Err(failure(NO_ENTITIES, Vec::new()));
        }
        Ok(holders)
    }

    pub(in crate::game) fn shows_holders(&self, context: &Ctx) -> bool {
        !context.source.silent || self.scoreboard.auto_updates_display()
    }

    pub(in crate::game) fn score_holder_name<'a>(&'a self, context: &'a Ctx, name: &str) -> Result<HolderName<'a>, CommandError> {
        match score_holders(context, name) {
            ScoreHolders::Hidden(text) => Ok(HolderName::Hashed(text.key())),
            ScoreHolders::Selector(selector) => {
                let view = match self.find_current(selector, &context.source) {
                    Some(current) => current?.and_then(|target| self.view(target)),
                    None => self.find_entities(selector, &context.source)?.into_iter().find_map(|target| self.view(target)),
                };
                Ok(borrowed_holder_name(view.ok_or_else(|| failure(NO_ENTITIES, Vec::new()))?))
            }
            _ => Ok(HolderName::Owned(self.score_holder(context, name)?.name)),
        }
    }

    pub(in crate::game) fn current_holder_name(&self, holders: &ScoreHolders, source: &CommandSource) -> Option<Result<HolderName<'static>, CommandError>> {
        let ScoreHolders::Selector(selector) = holders else {
            return None;
        };
        let current = self.find_current(selector, source)?;
        Some(current.and_then(|target| target.and_then(|target| self.view(target)).map(holder_name).ok_or_else(|| failure(NO_ENTITIES, Vec::new()))))
    }

    pub(in crate::game) fn score_holder(&self, context: &Ctx, name: &str) -> Result<Holder, CommandError> {
        let mut holders = self.score_holders(context, name, false)?;
        Ok(holders.swap_remove(0))
    }

    pub(in crate::game::commands) fn refreshed_holder(&self, holder: &Holder) -> Holder {
        if holder.display.is_none() {
            return holder.clone();
        }
        let target = self
            .player_by_name(&holder.name)
            .map(Target::Player)
            .or_else(|| uuid_from_string(&holder.name).and_then(|uuid| self.target_by_uuid(uuid)));
        target.and_then(|target| self.holder_of(target)).unwrap_or_else(|| holder.clone())
    }

    fn holder_of(&self, target: Target) -> Option<Holder> {
        Some(self.view(target)?.score_holder(self))
    }

    fn bare_holder_of(&self, target: Target) -> Option<Holder> {
        Some(self.view(target)?.holder(None))
    }
}

fn borrowed_holder_name(view: View<'_>) -> HolderName<'_> {
    match view {
        View::Player(player) => HolderName::Hashed(Key::of(&player.profile.name)),
        View::Entity(_, entity) => match entity.uuid_name() {
            Some((text, hash)) => HolderName::Hashed(Key { text, hash }),
            None => HolderName::Uuid(entity.uuid_key()),
        },
    }
}

fn holder_name(view: View) -> HolderName<'static> {
    match view {
        View::Player(player) => HolderName::Owned(player.profile.name.clone()),
        View::Entity(_, entity) => HolderName::Uuid(entity.uuid_key()),
    }
}

pub(in crate::game) enum HolderName<'c> {
    Hashed(Key<'c>),
    Uuid(UuidKey),
    Owned(String),
}

impl HolderName<'_> {
    pub(in crate::game) fn key(&self) -> Key<'_> {
        match self {
            HolderName::Hashed(key) => *key,
            HolderName::Uuid(key) => Key { text: key.text(), hash: key.hash() },
            HolderName::Owned(text) => Key::of(text),
        }
    }
}

impl Deref for HolderName<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            HolderName::Hashed(key) => key.text,
            HolderName::Uuid(key) => key.text(),
            HolderName::Owned(text) => text,
        }
    }
}

pub(in crate::game::commands) trait FeedbackName {
    fn feedback_tag(&self) -> Tag;
}

impl FeedbackName for Component {
    fn feedback_tag(&self) -> Tag {
        encode(self)
    }
}

impl FeedbackName for &Holder {
    fn feedback_tag(&self) -> Tag {
        encode(&self.feedback_name())
    }
}

pub(in crate::game::commands) struct Tracker<T = Component> {
    total: i32,
    count: i32,
    only: Option<T>,
    nonzero: i32,
    only_nonzero: Option<T>,
    named: bool,
}

impl<T> Default for Tracker<T> {
    fn default() -> Self {
        Tracker { total: 0, count: 0, only: None, nonzero: 0, only_nonzero: None, named: true }
    }
}

impl<T> Tracker<T> {
    pub(in crate::game::commands) fn shown_to(game: &Game, source: &CommandSource) -> Self {
        Tracker { named: game.shows_success(source, true), ..Tracker::default() }
    }

    pub(in crate::game::commands) fn named(&self) -> bool {
        self.named
    }
}

impl<'a> Tracker<&'a Holder> {
    pub(in crate::game::commands) fn track(&mut self, holder: &'a Holder, value: i32) {
        self.track_with(|| holder, value);
    }
}

impl<T: FeedbackName> Tracker<T> {
    pub(in crate::game::commands) fn track_with(&mut self, name: impl Fn() -> T, value: i32) {
        self.total = self.total.wrapping_add(value);
        self.count += 1;
        match self.count {
            1 if self.named => self.only = Some(name()),
            2 => self.only = None,
            _ => {}
        }
        if value != 0 {
            self.nonzero += 1;
            match self.nonzero {
                1 if self.named => self.only_nonzero = Some(name()),
                2 => self.only_nonzero = None,
                _ => {}
            }
        }
    }

    pub(in crate::game::commands) fn count_unnamed(&mut self, value: i32) {
        self.total = self.total.wrapping_add(value);
        self.count += 1;
        if value != 0 {
            self.nonzero += 1;
        }
    }

    pub(in crate::game::commands) fn nonzero_count(&self) -> i32 {
        self.nonzero
    }

    pub(in crate::game::commands) fn feedback(
        &self,
        game: &Game,
        context: &Ctx,
        any: bool,
        single: impl FnOnce(Tag, i32) -> Tag,
        multiple: impl FnOnce(i32, i32) -> Tag,
    ) -> i32 {
        self.report(game, context, any, true, single, multiple)
    }

    pub(in crate::game::commands) fn report(
        &self,
        game: &Game,
        context: &Ctx,
        any: bool,
        broadcast: bool,
        single: impl FnOnce(Tag, i32) -> Tag,
        multiple: impl FnOnce(i32, i32) -> Tag,
    ) -> i32 {
        game.send_success(&context.source, || self.dispatch(any, single, multiple), broadcast);
        self.total
    }

    pub(in crate::game::commands) fn dispatch<R>(
        &self,
        any: bool,
        single: impl FnOnce(Tag, i32) -> R,
        multiple: impl FnOnce(i32, i32) -> R,
    ) -> R {
        let (only, count) = if any { (&self.only, self.count) } else { (&self.only_nonzero, self.nonzero) };
        match only {
            Some(name) => single(name.feedback_tag(), self.total),
            None => multiple(count, self.total),
        }
    }

    pub(in crate::game::commands) fn total(&self) -> i32 {
        self.total
    }
}
