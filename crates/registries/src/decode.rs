use std::cell::RefCell;

use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields, either};
use calcite_java::json::JsonElement;
use calcite_java::{double_to_string, float_to_string};
use calcite_nbt::Tag;

use crate::references;
use crate::schema::{Case, Dispatch, DoubleRange, Field, FloatRange, IntRange, Kinds, ListShape, Presence, RangeMessage, Schema};
use crate::value::Value;

const ROOT: &str = "minecraft:root";

pub type TextDecoder = for<'a> fn(&'a JsonElement, &mut Named) -> DataResult<'a, Tag>;

pub struct Decoding<'s> {
    pub loading: &'s dyn Fn(&str) -> bool,
    pub tag_exists: &'s dyn Fn(&str, &str) -> bool,
    pub text: TextDecoder,
    pub references: RefCell<Vec<(&'static str, String)>>,
    pub tags: RefCell<Vec<(&'static str, String)>>,
    pub logged: RefCell<Vec<String>>,
}

pub type Named = Vec<(&'static str, String)>;

fn not_loading(_: &str) -> bool {
    false
}

fn any_tag(_: &str, _: &str) -> bool {
    true
}

impl Decoding<'static> {
    pub fn detached() -> Decoding<'static> {
        Decoding { loading: &not_loading, tag_exists: &any_tag, text: crate::text::plain, references: RefCell::default(), tags: RefCell::default(), logged: RefCell::default() }
    }
}

impl Decoding<'_> {
    pub fn take_references(&self) -> (Named, Named) {
        (self.references.take(), self.tags.take())
    }
}

pub fn decode<'a>(decoding: &Decoding, schema: &'static Schema, input: &'a JsonElement) -> DataResult<'a, Value> {
    match schema {
        Schema::Unit => json::map(input).map(|_| Value::Unit),
        Schema::Bool => json::boolean(input).map(Value::Bool),
        Schema::Int(range) => int(input, *range),
        Schema::Long => json::long(input).map(Value::Long),
        Schema::Float(range) => float(input, *range),
        Schema::Double(range) => double(input, *range),
        Schema::String => json::string(input).map(|text| Value::String(text.to_owned())),
        Schema::Identifier => references::identifier(input).map(Value::String),
        Schema::Enum(names) => enumerated(names, input),
        Schema::Text => {
            let mut named = Named::new();
            let text = (decoding.text)(input, &mut named);
            decoding.references.borrow_mut().extend(named);
            text.map(Value::Text)
        }
        Schema::Reference(reference) => references::reference(decoding, reference, input),
        Schema::HolderSet(registry) => references::holder_set(decoding, registry, input),
        Schema::Holders(shape) => references::holders(decoding, shape, input),
        Schema::List(shape) => list(decoding, shape, input),
        Schema::Compact(element) => compact(decoding, element, input),
        Schema::Map(key, value) => map(decoding, key, value, input),
        Schema::Record(fields) => json::map(input).flat_map(|members| record(decoding, fields, members)),
        Schema::Either(first, second) => either(decode(decoding, first, input), || decode(decoding, second, input)).map(|found| match found {
            calcite_codec::Either::Left(value) => Value::First(Box::new(value)),
            calcite_codec::Either::Right(value) => Value::Second(Box::new(value)),
        }),
        Schema::Dispatch(dispatch) => json::map(input).flat_map(|members| dispatched(decoding, dispatch, members)),
        Schema::Custom(custom) => custom.decode(decoding, input),
    }
}

pub fn record<'a>(decoding: &Decoding, fields: &'static [Field], members: &'a Members) -> DataResult<'a, Value> {
    let mut results = Fields::new();
    let mut values = Vec::with_capacity(fields.len());
    for field in fields {
        values.push(results.take(field_value(decoding, field, members)));
    }
    results.finish(|| values.into_iter().collect::<Option<Vec<Option<Value>>>>().map(Value::Record))
}

fn field_value<'a>(decoding: &Decoding, field: &'static Field, members: &'a Members) -> DataResult<'a, Option<Value>> {
    let element = |value: &'a JsonElement| decode(decoding, field.schema, value);
    match &field.presence {
        Presence::Required => json::field(members, field.name, element).map(Some),
        Presence::Optional => json::optional_field(members, field.name, element),
        Presence::Default(preset) | Presence::Filtered(preset) | Presence::Always(preset) => json::defaulted_field(members, field.name, || preset.value(), element).map(Some),
        Presence::Lenient(preset) => json::lenient_field(members, field.name, || preset.value(), element).map(Some),
        Presence::LenientOptional => json::lenient_field(members, field.name, || None, |value| element(value).map(Some)),
        Presence::Inline => match field.schema {
            Schema::Record(inner) => record(decoding, inner, members).map(Some),
            Schema::Dispatch(dispatch) => dispatched(decoding, dispatch, members).map(Some),
            Schema::Custom(custom) => custom.decode_members(decoding, members).map(Some),
            _ => panic!("an inline field must be a map codec"),
        },
    }
}

fn dispatched<'a>(decoding: &Decoding, dispatch: &'static Dispatch, members: &'a Members) -> DataResult<'a, Value> {
    let Some(kind) = json::get(members, dispatch.key) else {
        return json::no_key(members, dispatch.key);
    };
    kind_index(dispatch, kind).flat_map(move |index| {
        let Case { body, .. } = &dispatch.cases[index];
        let value = match body {
            Schema::Unit => DataResult::Success(Value::Unit),
            Schema::Record(fields) => record(decoding, fields, members),
            Schema::Dispatch(inner) => dispatched(decoding, inner, members),
            Schema::Custom(custom) => custom.decode_members(decoding, members),
            _ => panic!("a dispatched case must be a map codec"),
        };
        value.map(move |value| Value::Case(index as u16, Box::new(value)))
    })
}

fn kind_index<'a>(dispatch: &'static Dispatch, kind: &'a JsonElement) -> DataResult<'a, usize> {
    let find = |name: &str| dispatch.cases.iter().position(|case| case.name == name);
    match dispatch.kinds {
        Kinds::Names => json::string(kind).flat_map(move |name| match find(name) {
            Some(index) => DataResult::Success(index),
            None => DataResult::error(move || format!("Unknown element name: {name}")),
        }),
        Kinds::Registry(registry) => references::identifier(kind).flat_map(move |id| match find(&id) {
            Some(index) => DataResult::Success(index),
            None if calcite_data::registry(registry).and_then(|known| known.id_of(&id)).is_some() => references::unported(registry, &id),
            None => DataResult::error(move || format!("Unknown registry key in ResourceKey[{ROOT} / {registry}]: {id}")),
        }),
    }
}

fn int(input: &JsonElement, range: IntRange) -> DataResult<'_, Value> {
    json::int(input).flat_map(move |value| {
        if (range.min..=range.max).contains(&value) {
            return DataResult::Success(Value::Int(value));
        }
        DataResult::error(move || out_of_range(range.message, &range.min.to_string(), &range.max.to_string(), &value.to_string()))
    })
}

fn float(input: &JsonElement, range: FloatRange) -> DataResult<'_, Value> {
    json::float(input).flat_map(move |value| {
        let above = if range.min_exclusive { value > range.min } else { value >= range.min };
        if range.message.is_none() || (above && value <= range.max) {
            return DataResult::Success(Value::Float(value));
        }
        DataResult::error(move || out_of_range(range.message, &float_to_string(range.min), &float_to_string(range.max), &float_to_string(value)))
    })
}

fn double(input: &JsonElement, range: DoubleRange) -> DataResult<'_, Value> {
    json::double(input).flat_map(move |value| {
        if range.message.is_none() || (value >= range.min && value <= range.max) {
            return DataResult::Success(Value::Double(value));
        }
        DataResult::error(move || out_of_range(range.message, &double_to_string(range.min), &double_to_string(range.max), &double_to_string(value)))
    })
}

fn out_of_range(message: Option<RangeMessage>, min: &str, max: &str, value: &str) -> String {
    match message {
        Some(RangeMessage::Within) => format!("Value must be within range [{min};{max}]: {value}"),
        Some(RangeMessage::NonNegative) => format!("Value must be non-negative: {value}"),
        Some(RangeMessage::Positive) => format!("Value must be positive: {value}"),
        Some(RangeMessage::Outside) | None => format!("Value {value} outside of range [{min}:{max}]"),
    }
}

fn enumerated<'a>(names: &'static [&'static str], input: &'a JsonElement) -> DataResult<'a, Value> {
    json::string(input).flat_map(move |name| match names.iter().position(|candidate| *candidate == name) {
        Some(_) => DataResult::Success(Value::String(name.to_owned())),
        None => DataResult::error(move || format!("Unknown element name: {name}")),
    })
}

fn list<'a>(decoding: &Decoding, shape: &'static ListShape, input: &'a JsonElement) -> DataResult<'a, Value> {
    let element = |element| decode(decoding, shape.element, element);
    if shape.min == 1 && shape.max == usize::MAX {
        return json::list(input, element).flat_map(|items| if items.is_empty() { DataResult::fixed("List must have contents") } else { DataResult::Success(Value::List(items)) });
    }
    json::sized_list(input, (shape.min, shape.max), element).map(Value::List)
}

fn compact<'a>(decoding: &Decoding, element: &'static Schema, input: &'a JsonElement) -> DataResult<'a, Value> {
    let items = json::list(input, |item| decode(decoding, element, item));
    either(items, || decode(decoding, element, input).map(|value| vec![value])).map(|found| Value::List(found.unwrap()))
}

fn map<'a>(decoding: &Decoding, key: &'static Schema, value: &'static Schema, input: &'a JsonElement) -> DataResult<'a, Value> {
    json::map(input).flat_map(|members| {
        let mut results = Fields::new();
        let mut entries = Vec::with_capacity(members.len());
        for (name, element) in members {
            let key = results.take(decode(decoding, key, &JsonElement::String(name.clone())).detach());
            let value = results.take(decode(decoding, value, element));
            if let (Some(key), Some(value)) = (key, value) {
                entries.push((key, value));
            }
        }
        results.finish(|| Some(Value::Map(entries)))
    })
}
