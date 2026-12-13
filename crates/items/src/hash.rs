use std::sync::OnceLock;

use calcite_nbt::{Compound, Tag};

use crate::components;
use crate::components::shared::TEMPLATE_MAP;
use crate::decode::{Stored, decode};
use crate::registries;
use crate::schema::{Presence, Schema};
use crate::to_nbt::to_nbt;
use crate::value::{Patch, Value};
use crate::write::reference;

const EMPTY_MAP: [u8; 2] = [2, 3];
const LIST_START: u8 = 4;
const LIST_END: u8 = 5;
const BYTE: u8 = 6;
const SHORT: u8 = 7;
const INT: u8 = 8;
const LONG: u8 = 9;
const FLOAT: u8 = 10;
const DOUBLE: u8 = 11;
const STRING: u8 = 12;
const BOOLEAN: u8 = 13;
const BYTE_ARRAY: [u8; 2] = [14, 15];
const INT_ARRAY: [u8; 2] = [16, 17];
const LONG_ARRAY: [u8; 2] = [18, 19];
const STYLE_FLAGS: [&str; 6] = ["bold", "italic", "underlined", "strikethrough", "obfuscated", "interpret"];
const REMOVED: char = '!';
const ACTION: &str = "action";

pub type DialogHasher = fn(&Tag) -> Option<u32>;

static DIALOG_HASHER: OnceLock<DialogHasher> = OnceLock::new();

pub fn install_dialog_hasher(hasher: DialogHasher) {
    let _ = DIALOG_HASHER.set(hasher);
}

const CASTAGNOLI: u32 = 0x82F6_3B78;
static TABLE: [u32; 256] = table();

const fn table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ CASTAGNOLI } else { crc >> 1 };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes
        .iter()
        .fold(!0u32, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8))
}

fn tagged(tag: u8, payload: &[u8]) -> u32 {
    let mut bytes = Vec::with_capacity(payload.len() + 1);
    bytes.push(tag);
    bytes.extend_from_slice(payload);
    crc(&bytes)
}

pub fn boolean(value: bool) -> u32 {
    crc(&[BOOLEAN, u8::from(value)])
}

pub fn string(text: &str) -> u32 {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut bytes = Vec::with_capacity(units.len() * 2 + 5);
    bytes.push(STRING);
    bytes.extend_from_slice(&(units.len() as i32).to_le_bytes());
    for unit in units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    crc(&bytes)
}

pub fn list(hashes: impl Iterator<Item = u32>) -> u32 {
    let mut bytes = vec![LIST_START];
    for hash in hashes {
        bytes.extend_from_slice(&hash.to_le_bytes());
    }
    bytes.push(LIST_END);
    crc(&bytes)
}

pub fn map(mut entries: Vec<(u32, u32)>) -> u32 {
    entries.sort_unstable();
    let mut bytes = vec![EMPTY_MAP[0]];
    for (key, value) in entries {
        bytes.extend_from_slice(&key.to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.push(EMPTY_MAP[1]);
    crc(&bytes)
}

fn array<const N: usize>(marks: [u8; 2], values: impl Iterator<Item = [u8; N]>) -> u32 {
    let mut bytes = vec![marks[0]];
    for value in values {
        bytes.extend_from_slice(&value);
    }
    bytes.push(marks[1]);
    crc(&bytes)
}

fn name(registry: &str, id: u32) -> u32 {
    string(registries::name_of(registry, id))
}

pub fn component(id: u16, value: &Value) -> i32 {
    hash(components::component(id).schema, value) as i32
}

pub fn nbt(tag: &Tag) -> u32 {
    match tag {
        Tag::Byte(value) => tagged(BYTE, &value.to_le_bytes()),
        Tag::Short(value) => tagged(SHORT, &value.to_le_bytes()),
        Tag::Int(value) => tagged(INT, &value.to_le_bytes()),
        Tag::Long(value) => tagged(LONG, &value.to_le_bytes()),
        Tag::Float(value) => tagged(FLOAT, &value.to_bits().to_le_bytes()),
        Tag::Double(value) => tagged(DOUBLE, &value.to_bits().to_le_bytes()),
        Tag::ByteArray(values) => array(BYTE_ARRAY, values.iter().map(|value| value.to_le_bytes())),
        Tag::String(text) => string(text),
        Tag::List(items) => list(items.iter().map(nbt)),
        Tag::Compound(compound) => map(compound.iter().map(|(key, value)| (string(key), nbt(value))).collect()),
        Tag::IntArray(values) => array(INT_ARRAY, values.iter().map(|value| value.to_le_bytes())),
        Tag::LongArray(values) => array(LONG_ARRAY, values.iter().map(|value| value.to_le_bytes())),
    }
}

pub fn hash(schema: &Schema, value: &Value) -> u32 {
    match (schema, value) {
        (Schema::Unit, _) => crc(&EMPTY_MAP),
        (Schema::Bool, Value::Bool(value)) => boolean(*value),
        (Schema::Int { .. }, Value::Int(value)) => tagged(INT, &value.to_le_bytes()),
        (Schema::UnsignedByte, Value::Int(value)) => tagged(BYTE, &[*value as u8]),
        (Schema::Long, Value::Long(value)) => tagged(LONG, &value.to_le_bytes()),
        (Schema::Float(_), Value::Float(value)) => tagged(FLOAT, &value.to_bits().to_le_bytes()),
        (Schema::Double, Value::Double(value)) => tagged(DOUBLE, &value.to_bits().to_le_bytes()),
        (Schema::String { .. } | Schema::Identifier, Value::String(text)) => string(text),
        (Schema::Text, Value::Nbt(tag)) => text(tag),
        (Schema::Compound { flattened_first: true }, Value::Nbt(tag)) => string(&tag.to_string()),
        (Schema::Compound { .. }, Value::Nbt(tag)) => nbt(tag),
        (Schema::Ints { .. }, Value::List(values)) => array(
            INT_ARRAY,
            values.iter().map(|value| match value {
                Value::Int(value) => value.to_le_bytes(),
                _ => unreachable!("an int list holds only ints"),
            }),
        ),
        (Schema::Item, Value::Reference(id)) => name("minecraft:item", *id),
        (Schema::Reference { registry, .. } | Schema::Holder { registry, .. }, Value::Reference(id)) => {
            name(registry, *id)
        }
        (Schema::Holder { inline, .. }, Value::Inline(value)) => hash(inline, value),
        (Schema::HolderSet { .. }, Value::Named(tag)) => string(&format!("#{tag}")),
        (Schema::HolderSet { registry }, Value::List(entries)) => match entries.as_slice() {
            [single] => name(registry, reference(single)),
            _ => list(entries.iter().map(|entry| name(registry, reference(entry)))),
        },
        (Schema::Enum(names, _), Value::Enum(index)) => string(names[*index as usize].0),
        (Schema::CompactList(shape), Value::List(values)) if values.len() == 1 => hash(shape.element, &values[0]),
        (Schema::List(shape) | Schema::CompactList(shape), Value::List(values)) => {
            list(values.iter().map(|value| hash(shape.element, value)))
        }
        (Schema::Map { key, value: element }, Value::Map(entries)) => map(
            entries
                .iter()
                .map(|(entry_key, entry_value)| (hash(key, entry_key), hash(element, entry_value)))
                .collect(),
        ),
        (Schema::Record(_) | Schema::Dispatch { .. }, _) => map(entries(schema, value)),
        (Schema::Either { first, tagged: false, .. }, value) => hash(first, value),
        (Schema::Either { first, second, .. }, Value::Choice(side, value)) => {
            hash(if *side == 0 { first } else { second }, value)
        }
        (Schema::Legacy { inner, .. } | Schema::Checked { inner, .. } | Schema::Lift { inner, .. }, value) => hash(inner, value),
        (Schema::Components { .. }, Value::Patch(patch)) => patch_hash(patch),
        (Schema::Custom(custom), value) => custom.hash(value),
        _ => unreachable!("an item value does not match the schema it was decoded with"),
    }
}

fn entries(schema: &Schema, value: &Value) -> Vec<(u32, u32)> {
    match (schema, value) {
        (Schema::Record(fields), Value::Record(values)) => {
            let mut entries = Vec::with_capacity(fields.len());
            for (field, value) in fields.iter().zip(values) {
                let written = match &field.presence {
                    Presence::Optional | Presence::Lenient => !value.is_absent(),
                    Presence::Default(preset) | Presence::LenientDefault(preset) => *value != preset.value(),
                    Presence::Required | Presence::Always(_) | Presence::Fallback(_) | Presence::Inline => true,
                };
                if !written {
                    continue;
                }
                if matches!(field.presence, Presence::Inline) {
                    entries.extend(self::entries(field.schema, value));
                } else {
                    entries.push((string(field.name), hash(field.schema, value)));
                }
            }
            entries
        }
        (Schema::Dispatch { key, cases, .. }, Value::Choice(index, value)) => {
            let case = &cases[*index as usize];
            let mut entries = self::entries(case.body, value);
            entries.push((string(key), string(case.name)));
            entries
        }
        (Schema::Either { first, tagged: false, .. }, value) => self::entries(first, value),
        (Schema::Either { first, second, .. }, Value::Choice(side, value)) => {
            self::entries(if *side == 0 { first } else { second }, value)
        }
        (Schema::Legacy { inner, .. } | Schema::Checked { inner, .. } | Schema::Lift { inner, .. }, value) => self::entries(inner, value),
        _ => match to_nbt(schema, value) {
            Tag::Compound(compound) => compound.iter().map(|(key, tag)| (string(key), nbt(tag))).collect(),
            _ => unreachable!("inlined values encode as compounds"),
        },
    }
}

fn patch_hash(patch: &Patch) -> u32 {
    map(patch
        .0
        .iter()
        .map(|(id, value)| {
            let component = components::component(*id);
            match value {
                Some(value) => (string(component.name), hash(component.schema, value)),
                None => (string(&format!("{REMOVED}{}", component.name)), crc(&EMPTY_MAP)),
            }
        })
        .collect())
}

struct Parts<'a> {
    fields: Vec<(&'a str, &'a Tag)>,
    extra: Vec<&'a Tag>,
}

fn parts(tag: &Tag) -> Parts<'_> {
    match tag {
        Tag::List(items) => {
            let mut first = parts(&items[0]);
            first.extra.extend(&items[1..]);
            first
        }
        Tag::Compound(compound) => Parts {
            fields: compound
                .iter()
                .filter(|(key, _)| !matches!(*key, "type" | "extra"))
                .collect(),
            extra: match compound.get("extra") {
                Some(Tag::List(items)) => items.iter().collect(),
                _ => Vec::new(),
            },
        },
        _ => Parts {
            fields: vec![("text", tag)],
            extra: Vec::new(),
        },
    }
}

pub fn patch(tag: &Tag) -> u32 {
    match crate::patch::decode(&Stored, tag, false) {
        calcite_codec::DataResult::Success(Value::Patch(patch)) => patch_hash(&patch),
        _ => nbt(tag),
    }
}

pub fn template_entries(tag: &Tag) -> Option<Vec<(u32, u32)>> {
    match decode(&Stored, &TEMPLATE_MAP, tag) {
        calcite_codec::DataResult::Success(template) => Some(entries(&TEMPLATE_MAP, &template)),
        _ => None,
    }
}

fn plain_entries(event: &Compound, special: impl Fn(&str, &Tag) -> Option<u32>) -> u32 {
    map(event.iter().map(|(key, value)| (string(key), special(key, value).unwrap_or_else(|| nbt(value)))).collect())
}

fn hover_event(event: &Compound, whole: &Tag) -> u32 {
    match event.string(ACTION) {
        Some("show_text") => plain_entries(event, |key, value| (key == "value").then(|| text(value))),
        Some("show_item") => match template_entries(whole) {
            Some(mut entries) => {
                entries.push((string(ACTION), string("show_item")));
                map(entries)
            }
            None => nbt(whole),
        },
        Some("show_entity") => plain_entries(event, |key, value| (key == "name").then(|| text(value))),
        _ => nbt(whole),
    }
}

fn click_event(event: &Compound, whole: &Tag) -> u32 {
    match event.string(ACTION) {
        Some("show_dialog") => plain_entries(event, |key, value| match (key, value, DIALOG_HASHER.get()) {
            ("dialog", Tag::Compound(_), Some(hasher)) => hasher(value),
            _ => None,
        }),
        _ => nbt(whole),
    }
}

pub fn text(tag: &Tag) -> u32 {
    let parts = parts(tag);
    if parts.extra.is_empty()
        && let [("text", Tag::String(text))] = parts.fields.as_slice()
    {
        return string(text);
    }
    let mut entries: Vec<(u32, u32)> = parts
        .fields
        .iter()
        .map(|(key, value)| (string(key), text_field(key, value)))
        .collect();
    if !parts.extra.is_empty() {
        entries.push((string("extra"), list(parts.extra.iter().map(|tag| text(tag)))));
    }
    map(entries)
}

fn text_field(key: &str, value: &Tag) -> u32 {
    match (key, value) {
        (_, Tag::Byte(flag)) if STYLE_FLAGS.contains(&key) => boolean(*flag != 0),
        ("separator", _) => text(value),
        ("with", Tag::List(arguments)) => list(arguments.iter().map(|argument| match argument {
            Tag::Compound(_) | Tag::List(_) => text(argument),
            _ => nbt(argument),
        })),
        ("hover_event", Tag::Compound(event)) => hover_event(event, value),
        ("click_event", Tag::Compound(event)) => click_event(event, value),
        _ => nbt(value),
    }
}
