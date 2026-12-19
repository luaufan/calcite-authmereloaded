mod admin;
mod auth;
mod client_tree;
mod experiment_rules;
mod skins;
pub(in crate::game) use experiment_rules::{enabled_features, set_features};
pub(in crate::game) use give::{broadcast_inventory, play_pickup_sound};
mod advancement;
mod arguments;
pub(in crate::game) use arguments::{CommandItems, GAME_MODES};
mod attribute;
mod bans;
mod blocks;
mod bossbar;
mod bounds;
mod chain;
mod clear;
pub(in crate::game) mod coordinates;
pub(in crate::game) use coordinates::in_spawnable_bounds;
mod data;
mod compute;
mod datapack;
mod dialog;
mod difficulty;
mod execute;
mod debug;
pub(in crate::game) mod execution;
mod damage;
mod effect;
mod enchant;
mod escaped;
mod experience;
mod fetch_profile;
mod fill_biome;
mod forceload;
mod function;
mod game_mode;
mod game_rules;
mod game_test;
mod give;
mod help;
mod info;
#[cfg(test)]
mod inventory;
mod item;
mod item_sources;
mod item_writes;
mod kick;
mod list;
mod locate;
mod loot;
mod message;
mod message_text;
mod messaging;
pub(in crate::game) mod nbt_path;
pub(crate) use nbt_path::stored::{check_loot_path, copy_custom_data, stored_number};
mod operators;
mod particle;
mod perf;
mod place;
mod publish;
mod jfr;
mod post_effect;
pub(in crate::game) mod profiles;
mod random;
mod recipe;
mod reload;
mod ride;
mod rotate;
mod schedule;
mod scoreboard;
pub(in crate::game) mod selector;
mod signing;
mod sounds;
mod source;
mod name_source;
mod spawn;
mod spectate;
mod spread;
mod stopwatch;
mod summon;
mod suggestions;
mod validation;
mod swing;
mod tag;
mod target;
mod team;
mod teleport;
mod tellraw;
mod tick;
mod time;
mod title;
mod transfer;
mod trigger;
mod waypoint;
mod weather;
mod whitelist;
mod world_border;

use std::rc::Rc;
use std::sync::{LazyLock, OnceLock};

use calcite_brigadier::{BuiltIn, Context, ContextChain, Family, Flags, Kind, StringReader, SyntaxError, Tree};
use calcite_data::{CommandNodeData, CommandNodeKind, CommandSelection, command_nodes, command_nodes_of, command_selection};
use calcite_java::character::utf16_len;
use calcite_nbt::Tag;
use calcite_protocol::plain_text;

use super::Game;
use execution::{Callback, Control, Escape, Failure, Step};
use super::text::Text;
use arguments::{Parser, Value};
use suggestions::Suggester;

pub(in crate::game) use debug::DebugProfiler;
pub(in crate::game) use perf::PerfRecorder;
pub(in crate::game) use jfr::JfrRecording;
pub(in crate::game) use fetch_profile::{fetched_profile_report, profile_tag};
pub(in crate::game) use execution::{Reentrant, Tracer};
pub(in crate::game) use message::{CommandError, Message, failure, failure_at};
pub use source::{CommandSource, FUNCTION_LEVEL, Source, Sources};
pub(in crate::game) use validation::validate_deferred;
pub(in crate::game) use client_tree::client_tree;
pub(in crate::game) use messaging::Delivery;
pub(in crate::game) use target::{Target, View};

const CONTEXT_AMOUNT: usize = 10;
const ELLIPSIS: &str = "...";

pub struct Vanilla;

impl Family for Vanilla {
    type Source = Source;
    type Parser = Parser;
    type Value = Value;
    type Message = Message;

    fn can_use(source: &Source, level: u8) -> bool {
        source.permission >= level
    }

    fn parse_argument(parser: &Parser, reader: &mut StringReader, source: &Source) -> Result<Value, CommandError> {
        parser.parse(reader, source)
    }
}

pub type Ctx = Context<Source, Value>;
pub use chain::Chain;
pub type Executor = fn(&mut Game, &Ctx) -> Result<i32, CommandError>;
pub type Modifier = fn(&mut Game, &Ctx) -> Result<Sources, CommandError>;
pub type Filter = fn(&mut Game, &Ctx) -> Result<bool, CommandError>;
pub type Parse<'a> = calcite_brigadier::ParseResults<'a, Vanilla>;
pub type CustomExecutor = fn(&mut Game, &mut Control, &Source, &Rc<Chain>, execution::ChainModifiers) -> Result<(), Failure>;
pub type CustomModifier = fn(&mut Game, &mut Control, Step) -> Result<(), Escape>;

const EXECUTORS: &[&[(&str, Executor)]] = &[
    admin::EXECUTORS,
    debug::EXECUTORS,
    advancement::EXECUTORS,
    datapack::EXECUTORS,
    dialog::EXECUTORS,
    reload::EXECUTORS,
    ride::EXECUTORS,
    schedule::EXECUTORS,
    attribute::EXECUTORS,
    bans::EXECUTORS,
    blocks::EXECUTORS,
    bossbar::EXECUTORS,
    clear::EXECUTORS,
    difficulty::EXECUTORS,
    damage::EXECUTORS,
    effect::EXECUTORS,
    enchant::EXECUTORS,
    experience::EXECUTORS,
    fill_biome::EXECUTORS,
    forceload::EXECUTORS,
    game_mode::EXECUTORS,
    give::EXECUTORS,
    help::EXECUTORS,
    info::EXECUTORS,
    kick::EXECUTORS,
    list::EXECUTORS,
    locate::EXECUTORS,
    messaging::EXECUTORS,
    operators::EXECUTORS,
    particle::EXECUTORS,
    perf::EXECUTORS,
    jfr::EXECUTORS,
    post_effect::EXECUTORS,
    publish::EXECUTORS,
    random::EXECUTORS,
    recipe::EXECUTORS,
    scoreboard::EXECUTORS,
    spawn::EXECUTORS,
    spectate::EXECUTORS,
    spread::EXECUTORS,
    stopwatch::EXECUTORS,
    summon::EXECUTORS,
    swing::EXECUTORS,
    tag::EXECUTORS,
    team::EXECUTORS,
    teleport::EXECUTORS,
    rotate::EXECUTORS,
    tellraw::EXECUTORS,
    tick::EXECUTORS,
    time::EXECUTORS,
    title::EXECUTORS,
    transfer::EXECUTORS,
    trigger::EXECUTORS,
    waypoint::EXECUTORS,
    weather::EXECUTORS,
    fetch_profile::EXECUTORS,
    game_test::EXECUTORS,
    place::EXECUTORS,
    whitelist::EXECUTORS,
    world_border::EXECUTORS,
];

type Generated<T> = fn() -> Vec<(String, T)>;

const GENERATED_EXECUTORS: &[Generated<Executor>] = &[
    blocks::clone_executors,
    blocks::fill_executors,
    data::executors,
    compute::executors,
    execute::executors,
    game_rules::executors,
    sounds::executors,
    team::executors,
    bossbar::executors,
    item::executors,
    loot::executors,
];

const GENERATED_MODIFIERS: &[Generated<Modifier>] = &[execute::modifiers];

const GENERATED_CUSTOM_EXECUTORS: &[Generated<CustomExecutor>] = &[function::executors, debug::executors];

const CUSTOM_MODIFIERS: &[(&str, CustomModifier)] = &[
    ("return run", function::return_run),
    ("execute if function name", function::if_function::<true>),
    ("execute unless function name", function::if_function::<false>),
];

const SUGGESTERS: &[&[(&str, Suggester)]] = &[
    advancement::SUGGESTERS,
    attribute::SUGGESTERS,
    datapack::SUGGESTERS,
    function::SUGGESTERS,
    schedule::SUGGESTERS,
    bans::SUGGESTERS,
    bossbar::SUGGESTERS,
    tick::SUGGESTERS,
    operators::SUGGESTERS,
    random::SUGGESTERS,
    recipe::SUGGESTERS,
    scoreboard::SUGGESTERS,
    stopwatch::SUGGESTERS,
    game_test::SUGGESTERS,
    place::SUGGESTERS,
    post_effect::SUGGESTERS,
    summon::SUGGESTERS,
    tag::SUGGESTERS,
    team::SUGGESTERS,
    time::SUGGESTERS,
    trigger::SUGGESTERS,
    whitelist::SUGGESTERS,
];

const GENERATED_SUGGESTERS: &[Generated<Suggester>] = &[data::suggesters, execute::suggesters, sounds::suggesters];

#[derive(Clone, Copy, Default)]
#[repr(align(64))]
struct Handlers {
    custom_modifier: Option<CustomModifier>,
    filter: Option<Filter>,
    modifier: Option<Modifier>,
    custom_executor: Option<CustomExecutor>,
    executor: Option<Executor>,
}

pub struct Commands {
    pub tree: Tree<Parser>,
    handlers: Vec<Handlers>,
    suggesters: Vec<Option<Suggester>>,
}

// Whether the AuthMe and SkinsRestorer replacements are switched on in server.properties. Set before
// the command tables are first used, like the feature flags in experiment_rules.
static EXTENSIONS: OnceLock<(bool, bool)> = OnceLock::new();

pub fn set_extensions(auth: bool, skins: bool) {
    let _ = EXTENSIONS.set((auth, skins));
}

fn extensions() -> (bool, bool) {
    EXTENSIONS.get().copied().unwrap_or((false, false))
}

pub static COMMANDS: LazyLock<Commands> = LazyLock::new(|| Commands::load().unwrap_or_else(|error| panic!("{error}")));

impl Commands {
    fn load() -> Result<Commands, String> {
        let nodes = command_nodes();
        let mut tree = Tree::default();
        let (parents, paths) = node_paths(nodes);
        let other_paths = node_paths(command_nodes_of(other_selection())).1;
        let place = |path: &str, accepts: fn(&CommandNodeData) -> bool, what: &str| -> Result<Option<usize>, String> {
            match paths.iter().position(|known| known == path).filter(|&id| accepts(&nodes[id])) {
                Some(id) => Ok(Some(id)),
                None if other_paths.iter().any(|known| known == path) => Ok(None),
                None => Err(format!("no {what} {path}")),
            }
        };
        let executable: fn(&CommandNodeData) -> bool = |node| node.executable;
        let modifying: fn(&CommandNodeData) -> bool = |node| node.modifier;
        let suggesting: fn(&CommandNodeData) -> bool = |node| node.suggests;
        for (id, node) in nodes.iter().enumerate() {
            if id == 0 {
                continue;
            }
            let parent = parents[id];
            let kind = match node.kind {
                CommandNodeKind::Root => return Err(format!("command node {} is a second root", paths[id])),
                CommandNodeKind::Literal => Kind::Literal(node.name.to_owned()),
                CommandNodeKind::Argument => Kind::Argument {
                    name: node.name.into(),
                    parser: Parser::from_data(node)?,
                },
            };
            let flags = Flags {
                level: node.level,
                executable: node.executable,
                fork: node.fork,
                modifier: node.modifier,
            };
            let added = tree.add(parent, kind, flags);
            assert_eq!(added, id, "command nodes come in tree order");
        }
        for (id, node) in nodes.iter().enumerate() {
            if let Some(target) = node.redirect {
                tree.set_redirect(id, target);
            }
        }
        let mut executors = vec![None; nodes.len()];
        let generated: Vec<(String, Executor)> = GENERATED_EXECUTORS.iter().flat_map(|list| list()).collect();
        let all = EXECUTORS
            .iter()
            .flat_map(|list| list.iter().copied())
            .chain(generated.iter().map(|(path, executor)| (path.as_str(), *executor)));
        for (path, executor) in all {
            if let Some(id) = place(path, executable, "executable command node")? {
                executors[id] = Some(executor);
            }
        }
        let mut modifiers = vec![None; nodes.len()];
        for (path, modifier) in GENERATED_MODIFIERS.iter().flat_map(|list| list()) {
            if let Some(id) = place(&path, modifying, "command node with a modifier")? {
                modifiers[id] = Some(modifier);
            }
        }
        let mut filters = vec![None; nodes.len()];
        for (path, filter) in execute::filters() {
            if let Some(id) = place(&path, modifying, "command node with a modifier")? {
                filters[id] = Some(filter);
            }
        }
        let mut custom_executors = vec![None; nodes.len()];
        for (path, executor) in GENERATED_CUSTOM_EXECUTORS.iter().flat_map(|list| list()) {
            if let Some(id) = place(&path, executable, "executable command node")? {
                custom_executors[id] = Some(executor);
            }
        }
        let mut custom_modifiers = vec![None; nodes.len()];
        for &(path, modifier) in CUSTOM_MODIFIERS {
            if let Some(id) = place(path, modifying, "command node with a modifier")? {
                custom_modifiers[id] = Some(modifier);
            }
        }
        if let Some(id) = (1..nodes.len()).find(|&id| nodes[id].modifier && modifiers[id].is_none() && filters[id].is_none() && custom_modifiers[id].is_none()) {
            return Err(format!("command node {} has no modifier", paths[id]));
        }
        let mut suggesters = vec![None; nodes.len()];
        let generated: Vec<(String, Suggester)> = GENERATED_SUGGESTERS.iter().flat_map(|list| list()).collect();
        let all = SUGGESTERS
            .iter()
            .flat_map(|list| list.iter().copied())
            .chain(generated.iter().map(|(path, suggester)| (path.as_str(), *suggester)));
        for (path, suggester) in all {
            if let Some(id) = place(path, suggesting, "command node with its own suggestions")? {
                suggesters[id] = Some(suggester);
            }
        }
        let handlers = (0..nodes.len())
            .map(|id| Handlers {
                custom_modifier: custom_modifiers[id],
                filter: filters[id],
                modifier: modifiers[id],
                custom_executor: custom_executors[id],
                executor: executors[id],
            })
            .collect();
        let mut commands = Commands { tree, handlers, suggesters };
        experiment_rules::add(&mut commands);
        let (auth, skins) = extensions();
        if auth {
            auth::add(&mut commands);
        }
        if skins {
            skins::add(&mut commands);
        }
        Ok(commands)
    }

    fn grow(&mut self, len: usize) {
        self.handlers.resize(len, Handlers::default());
        self.suggesters.resize(len, None);
    }

    fn set_executor(&mut self, node: usize, executor: Executor) {
        self.handlers[node].executor = Some(executor);
    }

    fn handlers(&self, node: usize) -> &Handlers {
        &self.handlers[node]
    }

    fn executor(&self, node: usize) -> Option<Executor> {
        self.handlers[node].executor
    }

    fn custom_executor(&self, node: usize) -> Option<CustomExecutor> {
        self.handlers[node].custom_executor
    }

    fn suggester(&self, node: usize) -> Option<Suggester> {
        self.suggesters[node]
    }
}

fn other_selection() -> CommandSelection {
    match command_selection() {
        CommandSelection::Dedicated => CommandSelection::Integrated,
        CommandSelection::Integrated => CommandSelection::Dedicated,
    }
}

fn node_paths(nodes: &[CommandNodeData]) -> (Vec<usize>, Vec<String>) {
    let mut parents = vec![0; nodes.len()];
    let mut paths = vec![String::new(); nodes.len()];
    for (id, node) in nodes.iter().enumerate() {
        for &child in node.children {
            parents[child] = id;
        }
        if id == 0 {
            continue;
        }
        let parent = parents[id];
        paths[id] = if parent == 0 {
            node.name.to_owned()
        } else {
            format!("{} {}", paths[parent], node.name)
        };
    }
    (parents, paths)
}

pub fn trim_slash(command: &str) -> &str {
    command.strip_prefix('/').unwrap_or(command)
}

pub fn parse_command(source: Source, command: &str) -> Parse<'_> {
    calcite_brigadier::parse::<Vanilla>(&COMMANDS.tree, StringReader::new(command), source)
}

pub fn finish_parsing(parse: &Parse, command: &str) -> Result<Chain, CommandError> {
    if let Some(error) = calcite_brigadier::parse_error(parse) {
        return Err(error);
    }
    ContextChain::flatten(parse.context.build(&Rc::from(command)))
        .map(Chain::new)
        .ok_or_else(|| SyntaxError::at(BuiltIn::UnknownCommand, &parse.reader))
}

pub fn parse_line(command: &str, compilation: &Source) -> Result<Chain, CommandError> {
    let parse = parse_command(Rc::clone(compilation), command);
    finish_parsing(&parse, command)
}

impl Game {
    pub(in crate::game) fn perform_prefixed_command(&mut self, source: Source, command: &str) {
        self.perform_command(source, trim_slash(command));
    }

    pub(in crate::game) fn perform_command(&mut self, source: Source, command: &str) {
        self.perform_parsed(parse_command(source, command), command);
    }

    pub(in crate::game) fn perform_parsed(&mut self, parse: Parse, command: &str) {
        let source = Rc::clone(&parse.context.source);
        match finish_parsing(&parse, command) {
            Ok(chain) => {
                self.place_players();
                self.sync_vehicle_movements();
                let top = Rc::clone(&source);
                let executed = self.execute_in_context(|execution| {
                    execution.queue_command(Rc::new(chain), top, Callback::empty());
                });
                if let Err(Escape(error)) = executed {
                    self.send_failure(&source, error.into_fields().message.into_text());
                }
                self.flush_all_signals();
            }
            Err(error) => self.report_parse_error(&source, error, command),
        }
    }

    fn report_parse_error(&self, source: &CommandSource, error: CommandError, command: &str) {
        let error = error.into_fields();
        self.send_failure(source, error.message.into_text());
        let Some(context) = error.context else {
            return;
        };
        let input = context.input.as_str();
        let cursor = utf16_len(input).min(context.cursor_utf16());
        let mut text = Text::empty()
            .color("gray")
            .suggest_command(&format!("/{command}"));
        if cursor > CONTEXT_AMOUNT {
            text = text.append(Tag::String(ELLIPSIS.to_owned()));
        }
        let before = utf16_substring(input, cursor.saturating_sub(CONTEXT_AMOUNT), cursor);
        if !before.is_empty() {
            text = text.append(Tag::String(before));
        }
        if cursor < utf16_len(input) {
            let rest = utf16_substring(input, cursor, utf16_len(input));
            text = text.append(Text::literal(&rest).color("red").underlined().into_tag());
        }
        let here = Text::translatable("command.context.here", Vec::new())
            .color("red")
            .italic();
        self.send_failure(source, text.append(here.into_tag()).into_tag());
    }
}

pub(in crate::game) fn exception_text(error: &CommandError) -> String {
    let text = plain_text(&error.message.text());
    match &error.context {
        Some(context) => text + &context.position_text(),
        None => text,
    }
}

fn utf16_substring(text: &str, from: usize, to: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[from..to])
}
