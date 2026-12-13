use std::cell::{Cell, RefCell};

use calcite_java::json::JsonElement;
use calcite_nbt::{plain_key, quote_and_escape};

use crate::result::{DataResult, Fields, Message};

pub type Members = [(String, JsonElement)];

thread_local! {
    static FROM_NBT: Cell<bool> = const { Cell::new(false) };
    static NBT_TEXTS: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn from_nbt<T>(decode: impl FnOnce() -> T) -> T {
    let outer = FROM_NBT.replace(true);
    let decoded = decode();
    FROM_NBT.set(outer);
    decoded
}

pub fn from_nbt_texts<T>(texts: Vec<(usize, String)>, decode: impl FnOnce() -> T) -> T {
    let outer = NBT_TEXTS.replace(texts);
    let decoded = from_nbt(decode);
    NBT_TEXTS.set(outer);
    decoded
}

pub fn node_key(value: &JsonElement) -> usize {
    value as *const JsonElement as usize
}

pub fn members_key(members: &Members) -> usize {
    members.as_ptr() as usize
}

fn nbt_text(key: usize) -> Option<String> {
    NBT_TEXTS.with_borrow(|texts| texts.iter().find(|(known, _)| *known == key).map(|(_, text)| text.clone()))
}

pub fn nbt_source(value: &JsonElement) -> Option<String> {
    nbt_text(node_key(value)).filter(|_| nbt())
}

fn shown(value: &JsonElement) -> String {
    nbt_text(node_key(value)).unwrap_or_else(|| value.to_string())
}

fn nbt() -> bool {
    FROM_NBT.get()
}

pub fn reading_nbt() -> bool {
    nbt()
}

pub fn map(input: &JsonElement) -> DataResult<'_, &Members> {
    match input {
        JsonElement::Object(members) => DataResult::Success(members),
        other if nbt() => DataResult::error(move || format!("Not a map: {}", shown(other))),
        other => DataResult::error(move || format!("Not a JSON object: {other}")),
    }
}

pub fn get<'a>(members: &'a Members, name: &str) -> Option<&'a JsonElement> {
    members
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
        .filter(|value| **value != JsonElement::Null)
}

pub fn object_text(members: &Members) -> String {
    if let Some(text) = nbt_text(members_key(members)).filter(|_| nbt()) {
        return text;
    }
    JsonElement::Object(members.to_vec()).to_string()
}

fn missed_text(missed: &[(&String, &JsonElement)]) -> String {
    if !nbt() {
        return JsonElement::Object(missed.iter().map(|(name, entry)| ((*name).clone(), (*entry).clone())).collect()).to_string();
    }
    let mut entries: Vec<(Vec<u16>, String)> = missed
        .iter()
        .map(|(name, entry)| {
            let key = if plain_key(name) { (*name).clone() } else { quote_and_escape(name) };
            (name.encode_utf16().collect(), format!("{key}:{}", shown(entry)))
        })
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let entries: Vec<String> = entries.into_iter().map(|(_, entry)| entry).collect();
    format!("{{{}}}", entries.join(","))
}

pub fn field<'a, T>(
    members: &'a Members,
    name: &'static str,
    decode: impl FnOnce(&'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, T> {
    match get(members, name) {
        Some(value) => decode(value),
        None => no_key(members, name),
    }
}

pub fn no_key<'a, T>(members: &'a Members, name: &'static str) -> DataResult<'a, T> {
    DataResult::error(move || format!("No key {name} in MapLike[{}]", object_text(members)))
}

pub fn optional_field<'a, T>(
    members: &'a Members,
    name: &str,
    decode: impl FnOnce(&'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, Option<T>> {
    match get(members, name) {
        None => DataResult::Success(None),
        Some(value) => match decode(value) {
            DataResult::Success(value) => DataResult::Success(Some(value)),
            DataResult::Error(message, partial) => DataResult::Error(message, Some(partial)),
        },
    }
}

pub fn defaulted_field<'a, T>(
    members: &'a Members,
    name: &str,
    default: impl FnOnce() -> T,
    decode: impl FnOnce(&'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, T> {
    match get(members, name).map(decode) {
        None => DataResult::Success(default()),
        Some(DataResult::Error(message, None)) => DataResult::Error(message, Some(default())),
        Some(result) => result,
    }
}

pub fn lenient_field<'a, T>(
    members: &'a Members,
    name: &str,
    default: impl FnOnce() -> T,
    decode: impl FnOnce(&'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, T> {
    match get(members, name).map(decode) {
        Some(DataResult::Success(value)) => DataResult::Success(value),
        _ => DataResult::Success(default()),
    }
}

fn not_a_list<T>(input: &JsonElement) -> DataResult<'_, T> {
    if nbt() {
        return DataResult::error(move || format!("Not a list: {}", shown(input)));
    }
    DataResult::error(move || format!("Not a json array: {input}"))
}

pub fn list<'a, T>(input: &'a JsonElement, element: impl FnMut(&'a JsonElement) -> DataResult<'a, T>) -> DataResult<'a, Vec<T>> {
    sized_list(input, (0, usize::MAX), element)
}

pub fn sized_list<'a, T>(input: &'a JsonElement, (min, max): (usize, usize), mut element: impl FnMut(&'a JsonElement) -> DataResult<'a, T>) -> DataResult<'a, Vec<T>> {
    let JsonElement::Array(values) = input else {
        return not_a_list(input);
    };
    let mut decoded = Vec::new();
    let mut messages: Vec<Message<'a>> = Vec::new();
    for value in values {
        if decoded.len() >= max {
            continue;
        }
        match element(value) {
            DataResult::Success(value) => decoded.push(value),
            DataResult::Error(message, partial) => {
                messages.push(message);
                decoded.extend(partial);
            }
        }
    }
    let size = decoded.len();
    if size < min {
        return DataResult::error(move || format!("List is too short: {size}, expected range [{min}-{max}]"));
    }
    let total = values.len();
    if total > max {
        return DataResult::Error(Message::new(move || format!("List is too long: {total}, expected range [{min}-{max}]")), Some(decoded));
    }
    match messages.into_iter().rev().reduce(Message::append) {
        None => DataResult::Success(decoded),
        Some(message) => DataResult::Error(message, Some(decoded)),
    }
}

pub fn unbounded_map<'a, T>(input: &'a JsonElement, mut value: impl FnMut(&'a JsonElement) -> DataResult<'a, T>) -> DataResult<'a, Vec<(String, T)>> {
    keyed_map(input, |name| DataResult::Success(name.to_owned()), |_, entry| value(entry))
}

pub fn dispatched_map<'a, K, T>(
    input: &'a JsonElement,
    mut key: impl FnMut(&'a str) -> DataResult<'a, K>,
    value: impl FnMut(&K, &'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, Vec<(K, T)>> {
    let twice = |name: &'a str| match key(name) {
        DataResult::Error(message, partial) => {
            let text = message.render();
            DataResult::Error(Message::new(move || format!("{text}; {text}")), partial)
        }
        found => found,
    };
    keyed_map(input, twice, value)
}

pub fn keyed_map<'a, K, T>(
    input: &'a JsonElement,
    mut key: impl FnMut(&'a str) -> DataResult<'a, K>,
    mut value: impl FnMut(&K, &'a JsonElement) -> DataResult<'a, T>,
) -> DataResult<'a, Vec<(K, T)>> {
    map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let mut found = Vec::new();
        let mut missed = Vec::new();
        for (name, entry) in members {
            let decoded = key(name).flat_map(|key| value(&key, entry).map(|value| (key, value)));
            if !decoded.is_success() {
                missed.push((name, entry));
            }
            if let Some(decoded) = fields.take(decoded) {
                found.push(decoded);
            }
        }
        match fields.finish(|| Some(())) {
            DataResult::Success(()) => DataResult::Success(found),
            DataResult::Error(message, _) => {
                let missed = missed_text(&missed);
                DataResult::Error(Message::new(move || format!("{} missed input: {missed}", message.render())), Some(found))
            }
        }
    })
}

pub fn string(input: &JsonElement) -> DataResult<'_, &str> {
    match input {
        JsonElement::String(text) => DataResult::Success(text),
        _ if nbt() => DataResult::fixed("Not a string"),
        other => DataResult::error(move || format!("Not a string: {other}")),
    }
}

pub fn boolean(input: &JsonElement) -> DataResult<'_, bool> {
    match input {
        JsonElement::Bool(flag) => DataResult::Success(*flag),
        _ if nbt() => double(input).map(|value| value != 0.0),
        other => DataResult::error(move || format!("Not a boolean: {other}")),
    }
}

pub fn number(input: &JsonElement) -> DataResult<'_, &str> {
    match input {
        JsonElement::Number(text) => DataResult::Success(text),
        _ if nbt() => DataResult::fixed("Not a number"),
        other => DataResult::error(move || format!("Not a number: {other}")),
    }
}

pub fn int(input: &JsonElement) -> DataResult<'_, i32> {
    number(input).map(int_value)
}

pub fn long(input: &JsonElement) -> DataResult<'_, i64> {
    number(input).map(long_value)
}

pub fn float(input: &JsonElement) -> DataResult<'_, f32> {
    number(input).map(|text| text.parse::<f32>().unwrap_or(f32::NAN))
}

pub fn double(input: &JsonElement) -> DataResult<'_, f64> {
    number(input).map(|text| text.parse::<f64>().unwrap_or(f64::NAN))
}

pub fn int_value(text: &str) -> i32 {
    if let Ok(value) = text.parse::<i32>() {
        return value;
    }
    if let Ok(value) = text.parse::<i64>() {
        return value as i32;
    }
    big_decimal_truncated(text) as i32
}

pub fn long_value(text: &str) -> i64 {
    text.parse::<i64>().unwrap_or_else(|_| big_decimal_truncated(text))
}

fn big_decimal_truncated(text: &str) -> i64 {
    let value = text.parse::<f64>().unwrap_or(0.0).trunc();
    let wrapped = value.rem_euclid(18_446_744_073_709_551_616.0);
    (wrapped as u64) as i64
}

pub fn int_range(input: &JsonElement, min: i32, max: i32) -> DataResult<'_, i32> {
    int(input).flat_map(move |value| {
        if (min..=max).contains(&value) {
            DataResult::Success(value)
        } else {
            DataResult::error(move || format!("Value {value} outside of range [{min}:{max}]"))
        }
    })
}

pub fn float_range(input: &JsonElement, min: f32, max: f32) -> DataResult<'_, f32> {
    float(input).flat_map(move |value| {
        if value >= min && value <= max {
            DataResult::Success(value)
        } else {
            DataResult::error(move || {
                format!(
                    "Value {} outside of range [{}:{}]",
                    calcite_java::float_to_string(value),
                    calcite_java::float_to_string(min),
                    calcite_java::float_to_string(max)
                )
            })
        }
    })
}
