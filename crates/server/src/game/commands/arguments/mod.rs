mod getters;
mod item_predicate;
mod item_stack;
mod keywords;
mod loaded;
mod loot_argument;
mod particle;
mod resource_or_id;
mod resource_or_tag;
mod resource_selector;
mod scores;
mod slot_source;
pub(in crate::game) use item_stack::CommandItems;

use calcite_brigadier::arguments::{StringKind, parse_double, parse_float, parse_integer, parse_long, parse_string};
use calcite_brigadier::{BuiltIn, StringReader, SyntaxError};
use calcite_data::{CommandNodeData, identifier, recipes};
use calcite_java::round_double;
use calcite_nbt::{Compound, Tag};
use calcite_world::HeightmapKind;

use super::Ctx;
use super::blocks::{BlockInput, BlockPredicate, parse_block_input, parse_block_predicate};
use super::bounds::{self, Bounds};
use super::coordinates::{self, CoordinateType, Coordinates};
use super::message::{CommandError, Message, failure, failure_at, string as string_tag};
use super::message_text::MessageText;
use super::nbt_path::NbtPath;
use super::selector::{EntitySelector, SelectorParser};
use super::source::{Anchor, SELECTOR_LEVEL, Source, Validation};
use super::validation::validate_now;
use super::super::component::{Component, Decoding, Style, decode};
use super::super::functions::FunctionCache;
use super::super::scoreboard::{Criteria, HashedName};
use crate::world::registry_entries;
pub use getters::*;
pub use item_predicate::suggest_item_predicate;
pub use item_stack::{ItemInput, create_stack, suggest_item};
pub use loot_argument::LootArgument;
pub use keywords::{ANCHORS, SWING_ANIMATIONS, TEMPLATE_MIRRORS, TEMPLATE_ROTATIONS, heightmap_name};
pub use particle::{PARTICLE_TYPES, ParticleInput};
pub use resource_or_tag::{ResourceOrTag, suggest_resource_or_tag};
pub use loaded::LoadedRegistry;
pub use slot_source::{SlotArgument, suggest_item_slot, suggest_slot_source};
pub use scores::{HEX_COLOR_EXAMPLES, OPERATIONS, Operation, ScoreHolders, criteria, display_slot, operation, score_holders, style, team_color};
use scores::{parse_criteria, parse_operation, parse_score_holder, parse_slot, parse_style, parse_team_color, parse_hex_color};
use keywords::{parse_anchor, parse_heightmap, parse_named, parse_swing_animation, parse_swizzle};

const DIALOGS: &str = "minecraft:dialog";
const INVALID_COMPONENT: &str = "argument.component.invalid";
pub const GAME_MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
pub const TIME_UNITS: [(&str, i32); 4] = [("d", 24000), ("s", 20), ("t", 1), ("", 1)];

#[derive(Debug, Clone, PartialEq)]
pub enum Parser {
    Bool,
    Integer { min: i32, max: i32 },
    Long { min: i64, max: i64 },
    Float { min: f32, max: f32 },
    Double { min: f64, max: f64 },
    String(StringKind),
    Entity { single: bool, players_only: bool },
    GameProfile,
    Message,
    GameMode,
    Time { min: i32, max: i32 },
    IntRange,
    FloatRange,
    Identifier,
    Dimension,
    Anchor,
    Swizzle,
    Heightmap,
    Resource { registry: &'static str, entries: &'static [&'static str] },
    ResourceOrTag { registry: &'static str, entries: &'static [&'static str] },
    Loaded(LoadedRegistry),
    LoadedOrTag(LoadedRegistry),
    ResourceSelector { registry: &'static str },
    ResourceOrId { registry: &'static str, entries: &'static [&'static str] },
    Feature,
    LootTable(&'static str),
    LootPredicate(&'static str),
    LootModifier(&'static str),
    IntProvider(&'static str),
    FloatProvider(&'static str),
    Coordinates(CoordinateType),
    NbtCompound,
    NbtTag,
    NbtPath,
    Component,
    Objective,
    Criteria,
    ScoreHolder { multiple: bool },
    ScoreboardSlot,
    Operation,
    Style,
    Team,
    TeamColor,
    HexColor,
    Uuid,
    SwingAnimation,
    Named(&'static [&'static str]),
    BlockState,
    BlockPredicate,
    ItemStack,
    ItemPredicate,
    SlotSource,
    ItemSlot,
    Particle,
    Function,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Profiles {
    Selector(Box<EntitySelector>),
    Name(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Integer(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Objective(HashedName),
    Entity(Box<EntitySelector>),
    Profiles(Profiles),
    Message(MessageText),
    GameMode(u8),
    Identifier(String),
    IntRange(Bounds<i32>),
    FloatRange(Bounds<f64>),
    Anchor(Anchor),
    Axes([bool; 3]),
    Heightmap(HeightmapKind),
    Coordinates(Coordinates),
    Nbt(Tag),
    NbtPath(Box<NbtPath>),
    Component(Box<Component>),
    ScoreHolders(ScoreHolders),
    Criteria(Criteria),
    Slot(usize),
    Operation(Operation),
    Style(Box<Style>),
    TeamColor(usize),
    SwingAnimation(usize),
    Named(usize),
    BlockInput(Box<BlockInput>),
    BlockPredicate(Box<BlockPredicate>),
    Item(Box<ItemInput>),
    ItemPredicate(Box<calcite_items::ItemTest>),
    SlotSource(SlotArgument),
    Particle(Box<ParticleInput>),
    ResourceOrTag(ResourceOrTag),
    Function { tag: bool, id: String, cache: FunctionCache },
    ResourcePattern(String),
    Uuid(u128),
    Loot(LootArgument),
    Feature(std::sync::Arc<calcite_registries::value::Value>),
}

fn flag(node: &CommandNodeData, key: &str) -> Result<bool, String> {
    match node.property(key) {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        other => Err(format!("{} has a bad {key}: {other:?}", node.name)),
    }
}

fn bound<T: std::str::FromStr>(node: &CommandNodeData, key: &str, default: T) -> Result<T, String> {
    node.property(key).map_or(Ok(default), |text| {
        text.parse()
            .map_err(|_| format!("{} has a bad {key}: {text}", node.name))
    })
}

impl Parser {
    pub fn from_data(node: &CommandNodeData) -> Result<Parser, String> {
        Ok(match node.parser {
            "minecraft:bool" => Parser::Bool,
            "minecraft:integer" => Parser::Integer {
                min: bound(node, "min", i32::MIN)?,
                max: bound(node, "max", i32::MAX)?,
            },
            "minecraft:long" => Parser::Long {
                min: bound(node, "min", i64::MIN)?,
                max: bound(node, "max", i64::MAX)?,
            },
            "minecraft:float" => Parser::Float {
                min: bound(node, "min", -f32::MAX)?,
                max: bound(node, "max", f32::MAX)?,
            },
            "minecraft:double" => Parser::Double {
                min: bound(node, "min", -f64::MAX)?,
                max: bound(node, "max", f64::MAX)?,
            },
            "minecraft:word" => Parser::String(StringKind::Word),
            "minecraft:quoted_string" => Parser::String(StringKind::Phrase),
            "minecraft:greedy_string" => Parser::String(StringKind::Greedy),
            "minecraft:entity" => Parser::Entity {
                single: flag(node, "single_result")?,
                players_only: flag(node, "players_only")?,
            },
            "minecraft:game_profile" => Parser::GameProfile,
            "minecraft:message" => Parser::Message,
            "minecraft:gamemode" => Parser::GameMode,
            "minecraft:time" => Parser::Time {
                min: bound(node, "min", i32::MIN)?,
                max: bound(node, "max", i32::MAX)?,
            },
            "minecraft:resource_location" => Parser::Identifier,
            "minecraft:int_range" => Parser::IntRange,
            "minecraft:float_range" => Parser::FloatRange,
            "minecraft:dimension" => Parser::Dimension,
            "minecraft:entity_anchor" => Parser::Anchor,
            "minecraft:swizzle" => Parser::Swizzle,
            "minecraft:heightmap" => Parser::Heightmap,
            "minecraft:resource" => {
                let registry = node
                    .property("registry")
                    .ok_or_else(|| format!("{} has no registry", node.name))?;
                match (LoadedRegistry::of(registry), resource_entries(registry)) {
                    (Some(loaded), _) => Parser::Loaded(loaded),
                    (None, Some(entries)) => Parser::Resource { registry, entries },
                    (None, None) => return Err(unknown_registry(node, registry)),
                }
            }
            "minecraft:resource_or_tag" => {
                let registry = node
                    .property("registry")
                    .ok_or_else(|| format!("{} has no registry", node.name))?;
                match (LoadedRegistry::of(registry), resource_entries(registry)) {
                    (Some(loaded), _) => Parser::LoadedOrTag(loaded),
                    (None, Some(entries)) => Parser::ResourceOrTag { registry, entries },
                    (None, None) => return Err(unknown_registry(node, registry)),
                }
            }
            "minecraft:resource_selector" => match node.property("registry") {
                Some(registry) if registry == resource_selector::TEST_INSTANCES => Parser::ResourceSelector { registry },
                other => return Err(unknown_registry(node, other.unwrap_or_default())),
            },
            "minecraft:vec3" if flag(node, "auto_center")? => Parser::Coordinates(CoordinateType::Vec3),
            "minecraft:vec3" => Parser::Coordinates(CoordinateType::Offset),
            "minecraft:block_pos" => Parser::Coordinates(CoordinateType::BlockPos),
            "minecraft:column_pos" => Parser::Coordinates(CoordinateType::ColumnPos),
            "minecraft:vec2" if flag(node, "auto_center")? => Parser::Coordinates(CoordinateType::Vec2),
            "minecraft:rotation" => Parser::Coordinates(CoordinateType::Rotation),
            "minecraft:nbt_compound_tag" => Parser::NbtCompound,
            "minecraft:nbt_tag" => Parser::NbtTag,
            "minecraft:nbt_path" => Parser::NbtPath,
            "minecraft:component" => Parser::Component,
            "minecraft:objective" => Parser::Objective,
            "minecraft:objective_criteria" => Parser::Criteria,
            "minecraft:score_holder" => Parser::ScoreHolder {
                multiple: flag(node, "multiple")?,
            },
            "minecraft:scoreboard_slot" => Parser::ScoreboardSlot,
            "minecraft:operation" => Parser::Operation,
            "minecraft:style" => Parser::Style,
            "minecraft:team" => Parser::Team,
            "minecraft:team_color" => Parser::TeamColor,
            "minecraft:hex_color" => Parser::HexColor,
            "minecraft:uuid" => Parser::Uuid,
            "minecraft:swing_animation" => Parser::SwingAnimation,
            "minecraft:template_rotation" => Parser::Named(&TEMPLATE_ROTATIONS),
            "minecraft:template_mirror" => Parser::Named(&TEMPLATE_MIRRORS),
            "minecraft:block_state" => Parser::BlockState,
            "minecraft:block_predicate" => Parser::BlockPredicate,
            "minecraft:item_stack" => Parser::ItemStack,
            "minecraft:item_predicate" => Parser::ItemPredicate,
            "minecraft:slot_source" if loot_context(node)? == slot_source::SLOT_SOURCE_CONTEXT => Parser::SlotSource,
            "minecraft:item_slot" => Parser::ItemSlot,
            "minecraft:particle" => Parser::Particle,
            "minecraft:dialog" => match resource_entries(DIALOGS) {
                Some(entries) => Parser::ResourceOrId { registry: DIALOGS, entries },
                None => return Err(unknown_registry(node, DIALOGS)),
            },
            "minecraft:feature" => Parser::Feature,
            "minecraft:loot_table" => Parser::LootTable(loot_context(node)?),
            "minecraft:loot_predicate" => Parser::LootPredicate(loot_context(node)?),
            "minecraft:loot_modifier" => Parser::LootModifier(loot_context(node)?),
            "minecraft:context_int_provider" => Parser::IntProvider(loot_context(node)?),
            "minecraft:context_float_provider" => Parser::FloatProvider(loot_context(node)?),
            "minecraft:function" => Parser::Function,
            other => return Err(format!("{} uses the unknown parser {other}", node.name)),
        })
    }

    pub fn parse(&self, reader: &mut StringReader, source: &Source) -> Result<Value, CommandError> {
        let value = self.parse_value(reader, source)?;
        if source.validation == Validation::Immediate {
            validate_now(&value)?;
        }
        Ok(value)
    }

    fn parse_value(&self, reader: &mut StringReader, source: &Source) -> Result<Value, CommandError> {
        let allow_selectors = source.permission >= SELECTOR_LEVEL;
        Ok(match self {
            Parser::Bool => Value::Bool(reader.read_boolean()?),
            Parser::Integer { min, max } => Value::Integer(parse_integer(reader, *min, *max)?),
            Parser::Long { min, max } => Value::Long(parse_long(reader, *min, *max)?),
            Parser::Float { min, max } => Value::Float(parse_float(reader, *min, *max)?),
            Parser::Double { min, max } => Value::Double(parse_double(reader, *min, *max)?),
            Parser::String(kind) => Value::String(parse_string(reader, *kind)?),
            Parser::Entity { single, players_only } => {
                Value::Entity(Box::new(parse_entity(reader, allow_selectors, *single, *players_only)?))
            }
            Parser::GameProfile => Value::Profiles(parse_profiles(reader, allow_selectors)?),
            Parser::Message => Value::Message(MessageText::parse(reader, allow_selectors)?),
            Parser::GameMode => {
                let name = reader.read_unquoted_string();
                match GAME_MODES.iter().position(|mode| *mode == name) {
                    Some(mode) => Value::GameMode(mode as u8),
                    None => return Err(failure_at("argument.gamemode.invalid", vec![string_tag(name)], reader)),
                }
            }
            Parser::Time { min, max } => Value::Integer(parse_time(reader, *min, *max)?),
            Parser::IntRange => Value::IntRange(bounds::ints(reader)?),
            Parser::FloatRange => Value::FloatRange(bounds::doubles(reader)?),
            Parser::Identifier | Parser::Dimension => Value::Identifier(read_identifier(reader)?),
            Parser::Anchor => Value::Anchor(parse_anchor(reader)?),
            Parser::Swizzle => Value::Axes(parse_swizzle(reader)?),
            Parser::Heightmap => Value::Heightmap(parse_heightmap(reader)?),
            Parser::Resource { registry, entries } => Value::Identifier(parse_resource(reader, registry, |id| entries.contains(&id))?),
            Parser::Loaded(loaded) => Value::Identifier(parse_resource(reader, loaded.name(), |id| loaded.contains(id))?),
            Parser::ResourceOrId { registry, entries } => {
                match resource_or_id::parse_resource_or_id(reader, registry, |id| entries.contains(&id))? {
                    resource_or_id::ResourceOrId::Id(id, ()) => Value::Identifier(id),
                    resource_or_id::ResourceOrId::Inline(tag) => Value::Nbt(tag),
                }
            }
            Parser::Feature => match resource_or_id::parse_feature(reader)? {
                resource_or_id::ResourceOrId::Id(id, ()) => Value::Identifier(id),
                resource_or_id::ResourceOrId::Inline(feature) => Value::Feature(std::sync::Arc::new(feature)),
            },
            Parser::LootTable(context) => Value::Loot(loot_argument::parse_table(reader, context)?),
            Parser::LootPredicate(context) => Value::Loot(loot_argument::parse_predicate(reader, context)?),
            Parser::LootModifier(context) => Value::Loot(loot_argument::parse_modifier(reader, context)?),
            Parser::IntProvider(context) => Value::Loot(loot_argument::parse_int_provider(reader, context)?),
            Parser::FloatProvider(context) => Value::Loot(loot_argument::parse_float_provider(reader, context)?),
            Parser::ResourceOrTag { registry, entries } => {
                Value::ResourceOrTag(resource_or_tag::parse_resource_or_tag(reader, registry, |id| entries.contains(&id))?)
            }
            Parser::LoadedOrTag(loaded) => {
                Value::ResourceOrTag(resource_or_tag::parse_resource_or_tag(reader, loaded.name(), |id| loaded.contains(id))?)
            }
            Parser::ResourceSelector { .. } => Value::ResourcePattern(resource_selector::parse_resource_selector(reader)),
            Parser::Coordinates(kind) => Value::Coordinates(coordinates::parse(reader, *kind)?),
            Parser::NbtCompound => Value::Nbt(Tag::Compound(parse_compound(reader)?)),
            Parser::NbtTag => Value::Nbt(calcite_snbt::parse(reader)?),
            Parser::NbtPath => Value::NbtPath(Box::new(NbtPath::parse(reader)?)),
            Parser::Component => Value::Component(Box::new(parse_component(reader)?)),
            Parser::Objective => Value::Objective(HashedName::new(reader.read_unquoted_string().to_owned())),
            Parser::Team => Value::String(reader.read_unquoted_string().to_owned()),
            Parser::TeamColor => Value::TeamColor(parse_team_color(reader)?),
            Parser::HexColor => Value::Integer(parse_hex_color(reader)?),
            Parser::Uuid => Value::Uuid(parse_uuid_argument(reader)?),
            Parser::SwingAnimation => Value::SwingAnimation(parse_swing_animation(reader)?),
            Parser::Named(names) => Value::Named(parse_named(reader, names)?),
            Parser::Criteria => Value::Criteria(parse_criteria(reader)?),
            Parser::ScoreHolder { multiple } => Value::ScoreHolders(parse_score_holder(reader, allow_selectors, *multiple)?),
            Parser::ScoreboardSlot => Value::Slot(parse_slot(reader)?),
            Parser::Operation => Value::Operation(parse_operation(reader)?),
            Parser::Style => Value::Style(Box::new(parse_style(reader)?)),
            Parser::BlockState => Value::BlockInput(Box::new(parse_block_input(reader)?)),
            Parser::BlockPredicate => Value::BlockPredicate(Box::new(parse_block_predicate(reader)?)),
            Parser::ItemStack => Value::Item(Box::new(item_stack::parse_item(reader)?)),
            Parser::ItemPredicate => Value::ItemPredicate(Box::new(item_predicate::parse_item_predicate(reader)?)),
            Parser::SlotSource => Value::SlotSource(slot_source::parse_slot_source(reader)?),
            Parser::ItemSlot => Value::Integer(slot_source::parse_item_slot(reader)?),
            Parser::Particle => Value::Particle(Box::new(particle::parse_particle(reader)?)),
            Parser::Function => {
                let tag = reader.peek() == Some('#');
                if tag {
                    reader.skip();
                }
                Value::Function {
                    tag,
                    id: read_identifier(reader)?,
                    cache: FunctionCache::default(),
                }
            }
        })
    }
}

pub fn parse_compound(reader: &mut StringReader) -> Result<Compound, CommandError> {
    match calcite_snbt::parse(reader)? {
        Tag::Compound(compound) => Ok(compound),
        _ => Err(failure_at("argument.nbt.expected.compound", Vec::new(), reader)),
    }
}

fn parse_component(reader: &mut StringReader) -> Result<Component, CommandError> {
    let start = reader.cursor();
    let tag = calcite_snbt::parse::<Message>(reader)?;
    let decoding = Decoding::new();
    let decoded = decode(&decoding, &tag).into_result();
    if let Some(message) = decoding.thrown() {
        return Err(SyntaxError::at(Message::from(BuiltIn::ParseException { message }), reader));
    }
    decoded.map_err(|message| {
        reader.set_cursor(start);
        failure_at(INVALID_COMPONENT, vec![string_tag(&message)], reader)
    })
}

fn loot_context(node: &CommandNodeData) -> Result<&'static str, String> {
    node.property("context")
        .filter(|context| calcite_loot::validate::known_set(context))
        .ok_or_else(|| format!("{} has an unknown loot context {:?}", node.name, node.property("context")))
}

fn unknown_registry(node: &CommandNodeData, registry: &str) -> String {
    format!("{} reads the unknown registry {registry}", node.name)
}

pub fn resource_entries(registry: &str) -> Option<&'static [&'static str]> {
    registry_entries(registry).or_else(|| calcite_data::registry(registry).map(|found| found.entries))
}

fn parse_time(reader: &mut StringReader, min: i32, max: i32) -> Result<i32, CommandError> {
    let value = reader.read_double::<Message>()?;
    let unit = reader.read_unquoted_string();
    let Some(&(_, factor)) = TIME_UNITS.iter().find(|(name, _)| *name == unit) else {
        return Err(failure_at("argument.time.invalid_unit", Vec::new(), reader));
    };
    let ticks = round_double(value * f64::from(factor));
    if ticks < i64::from(min) {
        let arguments = vec![Tag::Int(min), Tag::Long(ticks)];
        return Err(failure_at("argument.time.tick_count_too_low", arguments, reader));
    }
    if ticks > i64::from(max) {
        let arguments = vec![Tag::Int(max), Tag::Long(ticks)];
        return Err(failure_at("argument.time.tick_count_too_high", arguments, reader));
    }
    Ok(ticks as i32)
}

fn parse_resource(reader: &mut StringReader, registry: &str, known: impl Fn(&str) -> bool) -> Result<String, CommandError> {
    let id = read_identifier(reader)?;
    if !known(&id) {
        let arguments = vec![string_tag(&id), string_tag(registry)];
        return Err(failure_at("argument.resource.not_found", arguments, reader));
    }
    Ok(id)
}

fn parse_entity(
    reader: &mut StringReader,
    allow_selectors: bool,
    single: bool,
    players_only: bool,
) -> Result<EntitySelector, CommandError> {
    let selector = SelectorParser::new(reader, allow_selectors).parse()?;
    if selector.max_results > 1 && single {
        reader.set_cursor(0);
        let key = if players_only { "argument.player.toomany" } else { "argument.entity.toomany" };
        return Err(failure_at(key, Vec::new(), reader));
    }
    if selector.includes_entities && players_only && !selector.current_entity {
        reader.set_cursor(0);
        return Err(failure_at("argument.player.entities", Vec::new(), reader));
    }
    Ok(selector)
}

fn parse_profiles(reader: &mut StringReader, allow_selectors: bool) -> Result<Profiles, CommandError> {
    if reader.peek() == Some('@') {
        let selector = SelectorParser::new(reader, allow_selectors).parse()?;
        if selector.includes_entities {
            return Err(failure_at("argument.player.entities", Vec::new(), reader));
        }
        return Ok(Profiles::Selector(Box::new(selector)));
    }
    let start = reader.cursor();
    while reader.peek().is_some_and(|c| c != ' ') {
        reader.skip();
    }
    Ok(Profiles::Name(reader.string()[start..reader.cursor()].to_owned()))
}

pub fn read_identifier(reader: &mut StringReader) -> Result<String, CommandError> {
    let start = reader.cursor();
    while reader.peek().is_some_and(allowed_in_identifier) {
        reader.skip();
    }
    match identifier::parse(&reader.string()[start..reader.cursor()]) {
        Some(id) => Ok(id),
        None => {
            reader.set_cursor(start);
            Err(failure_at("argument.id.invalid", Vec::new(), reader))
        }
    }
}

fn allowed_in_identifier(c: char) -> bool {
    matches!(c, '0'..='9' | 'a'..='z' | '_' | ':' | '/' | '.' | '-')
}

pub fn learnable_recipes() -> Vec<u16> {
    recipes().learnable().collect()
}

pub fn learnable_recipe(context: &Ctx, name: &str) -> Result<u16, CommandError> {
    let key = identifier(context, name);
    let data = recipes();
    data.id_of(key)
        .filter(|&id| !data.recipe(id).special)
        .ok_or_else(|| failure("argument.resource.not_found", vec![string_tag(key), string_tag(LoadedRegistry::Recipe.name())]))
}

fn parse_uuid_argument(reader: &mut StringReader) -> Result<u128, CommandError> {
    let remaining = reader.remaining();
    let length = remaining.bytes().take_while(|byte| byte.is_ascii_hexdigit() || *byte == b'-').count();
    if length > 0
        && let Ok(uuid) = calcite_java::uuid::parse_uuid(&remaining[..length])
    {
        reader.set_cursor(reader.cursor() + length);
        return Ok(uuid);
    }
    Err(failure_at("argument.uuid.invalid", Vec::new(), reader))
}
