use calcite_brigadier::{BuiltIn, StringReader, SyntaxError};
use calcite_codec as codec;
use calcite_java::uuid::parse_uuid;

use super::super::super::component::{Decoding, NAMED_COLORS, Style, decode_style};
use super::super::super::scoreboard::{Criteria, HashedName, slot_by_name};
use super::super::message::{CommandError, Message, failure, failure_at, string};
use super::super::selector::{EntitySelector, SelectorParser};
use super::super::Ctx;
use super::Value;
use super::getters::argument;

const OPAQUE: i32 = 0xFF00_0000_u32 as i32;
pub const HEX_COLOR_EXAMPLES: [&str; 2] = ["F00", "FF0000"];
const WILDCARD: &str = "*";
const HIDDEN_PREFIX: char = '#';
const INVALID_OPERATION: &str = "arguments.operation.invalid";
const INVALID_STYLE: &str = "argument.style.invalid";

#[derive(Debug, Clone, PartialEq)]
pub enum ScoreHolders {
    Selector(Box<EntitySelector>),
    Wildcard,
    Hidden(HashedName),
    Uuid(String, u128),
    Name(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Assign,
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Min,
    Max,
    Swap,
}

pub const OPERATIONS: [(&str, Operation); 9] = [
    ("=", Operation::Assign),
    ("+=", Operation::Add),
    ("-=", Operation::Subtract),
    ("*=", Operation::Multiply),
    ("/=", Operation::Divide),
    ("%=", Operation::Modulo),
    ("<", Operation::Min),
    (">", Operation::Max),
    ("><", Operation::Swap),
];

pub fn parse_score_holder(reader: &mut StringReader, allow_selectors: bool, multiple: bool) -> Result<ScoreHolders, CommandError> {
    if reader.peek() == Some('@') {
        let selector = SelectorParser::new(reader, allow_selectors).parse()?;
        if !multiple && selector.max_results > 1 {
            return Err(failure_at("argument.entity.toomany", Vec::new(), reader));
        }
        return Ok(ScoreHolders::Selector(Box::new(selector)));
    }
    let text = read_word(reader);
    Ok(if text == WILDCARD {
        ScoreHolders::Wildcard
    } else if text.starts_with(HIDDEN_PREFIX) {
        ScoreHolders::Hidden(HashedName::new(text))
    } else if let Ok(uuid) = parse_uuid(&text) {
        ScoreHolders::Uuid(text, uuid)
    } else {
        ScoreHolders::Name(text)
    })
}

pub fn parse_criteria(reader: &mut StringReader) -> Result<Criteria, CommandError> {
    let start = reader.cursor();
    let text = read_word(reader);
    let found = Criteria::by_name(&text).map_err(|message| SyntaxError::at(Message::from(BuiltIn::ParseException { message }), reader))?;
    found.ok_or_else(|| {
        reader.set_cursor(start);
        failure_at("argument.criteria.invalid", vec![string(&text)], reader)
    })
}

pub fn parse_slot(reader: &mut StringReader) -> Result<usize, CommandError> {
    let name = reader.read_unquoted_string().to_owned();
    slot_by_name(&name).ok_or_else(|| failure_at("argument.scoreboardDisplaySlot.invalid", vec![string(&name)], reader))
}

pub fn parse_operation(reader: &mut StringReader) -> Result<Operation, CommandError> {
    if !reader.can_read() {
        return Err(failure_at(INVALID_OPERATION, Vec::new(), reader));
    }
    let text = read_word(reader);
    OPERATIONS
        .iter()
        .find(|(name, _)| *name == text)
        .map(|&(_, operation)| operation)
        .ok_or_else(|| failure(INVALID_OPERATION, Vec::new()))
}

pub fn parse_style(reader: &mut StringReader) -> Result<Style, CommandError> {
    let start = reader.cursor();
    let tag = calcite_snbt::parse::<Message>(reader)?;
    let decoding = Decoding::new();
    let decoded = codec::map(&tag).flat_map(|map| decode_style(&decoding, map)).into_result();
    if let Some(message) = decoding.thrown() {
        return Err(SyntaxError::at(Message::from(BuiltIn::ParseException { message }), reader));
    }
    decoded.map_err(|message| {
        reader.set_cursor(start);
        failure_at(INVALID_STYLE, vec![string(&message)], reader)
    })
}

pub fn parse_team_color(reader: &mut StringReader) -> Result<usize, CommandError> {
    let name = reader.read_unquoted_string().to_owned();
    NAMED_COLORS
        .iter()
        .position(|color| *color == name)
        .ok_or_else(|| failure_at("argument.color.invalid", vec![string(&name)], reader))
}

pub fn parse_hex_color(reader: &mut StringReader) -> Result<i32, CommandError> {
    let text = reader.read_unquoted_string().to_owned();
    let channel = |digits: &str, doubled: bool| {
        let value = i32::from_str_radix(digits, 16).ok()?;
        Some(if doubled { value * 16 + value } else { value })
    };
    let channels = match text.len() {
        3 => [0, 1, 2].map(|index| channel(&text[index..index + 1], true)),
        6 => [0, 2, 4].map(|index| channel(&text[index..index + 2], false)),
        _ => [None; 3],
    };
    match channels {
        [Some(red), Some(green), Some(blue)] => Ok(OPAQUE | (red & 0xFF) << 16 | (green & 0xFF) << 8 | blue & 0xFF),
        _ => Err(failure_at("argument.hexcolor.invalid", vec![string(&text)], reader)),
    }
}

pub fn team_color(context: &Ctx, name: &str) -> usize {
    match argument(context, name) {
        Value::TeamColor(color) => *color,
        other => panic!("argument {name} is {other:?}, not a team color"),
    }
}

pub fn score_holders<'a>(context: &'a Ctx, name: &str) -> &'a ScoreHolders {
    match argument(context, name) {
        Value::ScoreHolders(holders) => holders,
        other => panic!("argument {name} is {other:?}, not score holders"),
    }
}

pub fn criteria<'a>(context: &'a Ctx, name: &str) -> &'a Criteria {
    match argument(context, name) {
        Value::Criteria(criteria) => criteria,
        other => panic!("argument {name} is {other:?}, not criteria"),
    }
}

pub fn display_slot(context: &Ctx, name: &str) -> usize {
    match argument(context, name) {
        Value::Slot(slot) => *slot,
        other => panic!("argument {name} is {other:?}, not a display slot"),
    }
}

pub fn operation(context: &Ctx, name: &str) -> Operation {
    match argument(context, name) {
        Value::Operation(operation) => *operation,
        other => panic!("argument {name} is {other:?}, not an operation"),
    }
}

pub fn style<'a>(context: &'a Ctx, name: &str) -> &'a Style {
    match argument(context, name) {
        Value::Style(style) => style,
        other => panic!("argument {name} is {other:?}, not a style"),
    }
}

fn read_word(reader: &mut StringReader) -> String {
    let start = reader.cursor();
    while reader.peek().is_some_and(|c| c != ' ') {
        reader.skip();
    }
    reader.string()[start..reader.cursor()].to_owned()
}
