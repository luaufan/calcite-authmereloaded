use calcite_data::translation;
use calcite_nbt::{Compound, Tag};

enum Part<'a> {
    Text(&'a str),
    Argument(usize),
}

const DEFAULT_NAMESPACE: &str = "minecraft";
const DEFAULT_ATLAS: &str = "minecraft:blocks";
const DEFAULT_ATLAS_PATH: &str = "blocks";
const MAX_PIECES: usize = 65536;
const MAX_LENGTH: usize = 1048576;
const UNPAIRED_SURROGATE: char = '?';
const UNRESOLVED_KINDS: [&str; 4] = ["keybind", "score", "selector", "nbt"];

pub fn plain_text(component: &Tag) -> String {
    let mut visitor = Visitor::default();
    visitor.component(component);
    visitor.out
}

#[derive(Default)]
struct Visitor {
    out: String,
    length: usize,
    pieces: usize,
    stopped: bool,
}

impl Visitor {
    fn accept(&mut self, text: &str) {
        if self.stopped {
            return;
        }
        self.pieces += 1;
        let remaining = MAX_LENGTH.saturating_sub(self.length);
        if self.pieces > MAX_PIECES || remaining == 0 {
            self.stopped = true;
            return;
        }
        for character in text.chars() {
            let width = character.len_utf16();
            if self.length + width > MAX_LENGTH {
                if self.length < MAX_LENGTH {
                    self.out.push(UNPAIRED_SURROGATE);
                    self.length += 1;
                }
                return;
            }
            self.out.push(character);
            self.length += width;
        }
    }

    fn component(&mut self, component: &Tag) {
        match component {
            Tag::String(text) => self.accept(text),
            Tag::List(parts) => {
                for part in parts {
                    self.component(part);
                }
            }
            Tag::Compound(fields) => {
                match (fields.get("text"), fields.get("translate")) {
                    (Some(Tag::String(text)), _) => self.accept(text),
                    (_, Some(Tag::String(key))) => self.translated(key, fields),
                    _ => self.other_contents(fields),
                }
                if let Some(Tag::List(extra)) = fields.get("extra") {
                    for sibling in extra {
                        self.component(sibling);
                    }
                }
            }
            other => self.primitive(other),
        }
    }

    fn other_contents(&mut self, fields: &Compound) {
        match UNRESOLVED_KINDS.into_iter().find_map(|kind| fields.get(kind).map(|value| (kind, value))) {
            Some(("keybind" | "selector", Tag::String(text))) => self.accept(text),
            Some(_) => {}
            None if fields.get("player").is_some() || fields.get("sprite").is_some() => self.object(fields),
            None => {}
        }
    }

    fn object(&mut self, fields: &Compound) {
        if let Some(fallback) = fields.get("fallback") {
            self.component(fallback);
            return;
        }
        match (fields.get("player"), fields.get("sprite")) {
            (Some(player), _) => match player_name(player) {
                Some(name) => self.accept(&format!("[{name} head]")),
                None => self.accept("[unknown player head]"),
            },
            (_, Some(Tag::String(sprite))) => {
                let sprite = short_name(sprite);
                match fields.get("atlas") {
                    Some(Tag::String(atlas)) if !is_default_atlas(atlas) => self.accept(&format!("[{sprite}@{}]", short_name(atlas))),
                    _ => self.accept(&format!("[{sprite}]")),
                }
            }
            _ => {}
        }
    }

    fn translated(&mut self, key: &str, fields: &Compound) {
        let fallback = match fields.get("fallback") {
            Some(Tag::String(fallback)) => Some(fallback.as_str()),
            _ => None,
        };
        let template = translation(key).or(fallback).unwrap_or(key);
        let arguments = match fields.get("with") {
            Some(Tag::List(arguments)) => arguments.as_slice(),
            _ => &[],
        };
        let Some(parts) = decompose(template, arguments.len()) else {
            self.accept(template);
            return;
        };
        for part in parts {
            match part {
                Part::Text(text) => self.accept(text),
                Part::Argument(index) => self.component(&arguments[index]),
            }
        }
    }

    fn primitive(&mut self, value: &Tag) {
        match value {
            Tag::Byte(value) => self.accept(&value.to_string()),
            Tag::Short(value) => self.accept(&value.to_string()),
            Tag::Int(value) => self.accept(&value.to_string()),
            Tag::Long(value) => self.accept(&value.to_string()),
            Tag::Double(value) => self.accept(&calcite_java::double_to_string(*value)),
            Tag::Float(value) => self.accept(&calcite_java::float_to_string(*value)),
            _ => {}
        }
    }
}

fn player_name(player: &Tag) -> Option<&str> {
    match player {
        Tag::String(name) => Some(name),
        Tag::Compound(profile) => match profile.get("name") {
            Some(Tag::String(name)) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

fn short_name(id: &str) -> &str {
    match id.split_once(':') {
        Some((DEFAULT_NAMESPACE, path)) => path,
        Some(_) => id,
        None => id,
    }
}

fn is_default_atlas(atlas: &str) -> bool {
    atlas == DEFAULT_ATLAS || atlas == DEFAULT_ATLAS_PATH
}

fn decompose(template: &str, argument_count: usize) -> Option<Vec<Part<'_>>> {
    let bytes = template.as_bytes();
    let mut parts = Vec::new();
    let mut next_argument = 0;
    let mut current = 0;
    while let Some((start, end, position, kind)) = find_format(bytes, current) {
        if start > current {
            parts.push(Part::Text(plain_segment(&template[current..start])?));
        }
        if kind == Some(b'%') && end - start == 2 {
            parts.push(Part::Text("%"));
        } else {
            if kind != Some(b's') {
                return None;
            }
            let index = match position {
                Some(digits) => digits.parse::<i32>().ok()?.checked_sub(1)?,
                None => {
                    next_argument += 1;
                    next_argument - 1
                }
            };
            let index = usize::try_from(index).ok().filter(|index| *index < argument_count)?;
            parts.push(Part::Argument(index));
        }
        current = end;
    }
    if current < template.len() {
        parts.push(Part::Text(plain_segment(&template[current..])?));
    }
    Some(parts)
}

fn plain_segment(text: &str) -> Option<&str> {
    (!text.contains('%')).then_some(text)
}

fn find_format(bytes: &[u8], from: usize) -> Option<(usize, usize, Option<&str>, Option<u8>)> {
    let mut start = from;
    while start < bytes.len() {
        if bytes[start] == b'%' {
            let digits_end = (start + 1..bytes.len())
                .find(|&index| !bytes[index].is_ascii_digit())
                .unwrap_or(bytes.len());
            let positioned = digits_end > start + 1 && bytes.get(digits_end) == Some(&b'$');
            let (type_at, position) = if positioned {
                let digits = std::str::from_utf8(&bytes[start + 1..digits_end]).ok();
                (digits_end + 1, digits)
            } else {
                (start + 1, None)
            };
            match bytes.get(type_at) {
                Some(&kind) if kind.is_ascii_alphabetic() || kind == b'%' => {
                    return Some((start, type_at + 1, position, Some(kind)));
                }
                None => return Some((start, type_at, position, None)),
                Some(_) => {}
            }
        }
        start += 1;
    }
    None
}
