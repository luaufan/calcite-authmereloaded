use std::cell::RefCell;

use calcite_codec::DataResult;
use calcite_java::json::JsonElement;
use calcite_java::{double_to_string, float_to_string};
use calcite_nbt::Tag;

use crate::catalog::WORLD_REGISTRIES;
use crate::decode::{Decoding, Named, decode};
use crate::encode::encode;
use crate::schema::Schema;
use crate::text::installed;
use crate::value::Value;

fn synchronized(registry: &str) -> bool {
    WORLD_REGISTRIES.iter().any(|data| data.name == registry && data.synced)
}

fn tag_exists(registry: &str, tag: &str) -> bool {
    calcite_data::tags().get(registry, tag).is_some()
}

pub fn json(tag: &Tag) -> JsonElement {
    match tag {
        Tag::Byte(value @ (0 | 1)) => JsonElement::Bool(*value == 1),
        Tag::Byte(value) => JsonElement::Number(value.to_string()),
        Tag::Short(value) => JsonElement::Number(value.to_string()),
        Tag::Int(value) => JsonElement::Number(value.to_string()),
        Tag::Long(value) => JsonElement::Number(value.to_string()),
        Tag::Float(value) => JsonElement::Number(float_to_string(*value)),
        Tag::Double(value) => JsonElement::Number(double_to_string(*value)),
        Tag::String(text) => JsonElement::String(text.clone()),
        Tag::ByteArray(values) => JsonElement::Array(values.iter().map(|value| JsonElement::Number(value.to_string())).collect()),
        Tag::IntArray(values) => JsonElement::Array(values.iter().map(|value| JsonElement::Number(value.to_string())).collect()),
        Tag::LongArray(values) => JsonElement::Array(values.iter().map(|value| JsonElement::Number(value.to_string())).collect()),
        Tag::List(items) => JsonElement::Array(items.iter().map(unwrapped).map(json).collect()),
        Tag::Compound(compound) => JsonElement::Object(compound.iter().map(|(key, value)| (key.to_owned(), json(value))).collect()),
    }
}

fn unwrapped(tag: &Tag) -> &Tag {
    match tag {
        Tag::Compound(compound) if compound.len() == 1 => compound.get("").unwrap_or(tag),
        other => other,
    }
}

fn never(_: &str) -> bool {
    false
}

pub fn decode_installed(schema: &'static Schema, input: &JsonElement) -> (Option<Value>, Option<String>) {
    let decoding = Decoding { loading: &never, tag_exists: &tag_exists, text: installed(), references: RefCell::default(), tags: RefCell::default(), logged: RefCell::default() };
    match decode(&decoding, schema, input) {
        DataResult::Success(value) => (Some(value), None),
        DataResult::Error(message, partial) => (partial, Some(message.render())),
    }
}

pub fn decode_installed_partial(schema: &'static Schema, tag: &Tag) -> (Option<Value>, Option<String>) {
    calcite_codec::nbt_json::decode_nbt(tag, |input| decode_installed(schema, input))
}

pub fn decode_installed_tag(schema: &'static Schema, tag: &Tag) -> Result<Value, String> {
    match decode_installed_partial(schema, tag) {
        (_, Some(message)) => Err(message),
        (value, None) => Ok(value.expect("a decode without an error has a value")),
    }
}

pub fn decode_inline(registry: &str, tag: &Tag) -> Result<Tag, String> {
    let (value, references) = decode_referencing(registry, tag)?;
    if let Some((registry, id)) = references.into_iter().find(|(registry, id)| calcite_data::entry_id(registry, id).is_none()) {
        return Err(format!("Failed to get element {id} from registry {registry}"));
    }
    Ok(value)
}

pub fn hash_inline(registry: &str, tag: &Tag) -> Option<u32> {
    let data = WORLD_REGISTRIES.iter().find(|data| data.name == registry && data.synced)?;
    let decoding = Decoding { loading: &synchronized, tag_exists: &tag_exists, text: installed(), references: RefCell::default(), tags: RefCell::default(), logged: RefCell::default() };
    let value = calcite_codec::nbt_json::decode_nbt(tag, |input| decode(&decoding, data.element, input).into_result()).ok()?;
    Some(crate::hash::hash(data.element, &value))
}

pub fn decode_referencing(registry: &str, tag: &Tag) -> Result<(Tag, Named), String> {
    let data = WORLD_REGISTRIES.iter().find(|data| data.name == registry && data.synced).unwrap_or_else(|| panic!("{registry} is a synchronized registry"));
    let decoding = Decoding { loading: &synchronized, tag_exists: &tag_exists, text: installed(), references: RefCell::default(), tags: RefCell::default(), logged: RefCell::default() };
    let value = calcite_codec::nbt_json::decode_nbt(tag, |input| decode(&decoding, data.element, input).into_result())?;
    let (references, tags) = decoding.take_references();
    if let Some((registry, tag)) = tags.into_iter().find(|(registry, tag)| !tag_exists(registry, tag)) {
        return Err(format!("Missing tag: '{tag}' in '{registry}'"));
    }
    Ok((encode(data.network_schema(), &value).into_java_order(), references))
}
