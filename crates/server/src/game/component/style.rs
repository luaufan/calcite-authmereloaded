use calcite_codec::{self as codec, DataResult, Either, Fields, either, field, list, optional_field};
use calcite_data::{identifier as identifiers, registry};
use calcite_java::uuid::parse_uuid;
use calcite_nbt::{Compound, Tag};

use super::decode::{Decoding, decode};
use super::{ClickEvent, HoverEvent, Style, TextColor};

const DIALOGS: &str = "minecraft:dialog";

const ACTION: &str = "action";
const ENTITY_TYPES: &str = "minecraft:entity_type";
const CHANNEL_SCALE: f32 = 255.0;
const COLOR_CHANNELS: usize = 4;
const UUID_INTS: usize = 4;
const MAX_RGB: i32 = 0xFF_FFFF;
const SECTION_SIGN: char = '\u{a7}';
const DELETE: char = '\u{7f}';

pub const NAMED_COLORS: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

#[derive(Clone, Copy)]
enum ClickAction {
    OpenUrl,
    OpenFile,
    RunCommand,
    SuggestCommand,
    ShowDialog,
    ChangePage,
    CopyToClipboard,
    Custom,
}

const CLICK_ACTIONS: [(&str, ClickAction); 8] = [
    ("open_url", ClickAction::OpenUrl),
    ("open_file", ClickAction::OpenFile),
    ("run_command", ClickAction::RunCommand),
    ("suggest_command", ClickAction::SuggestCommand),
    ("show_dialog", ClickAction::ShowDialog),
    ("change_page", ClickAction::ChangePage),
    ("copy_to_clipboard", ClickAction::CopyToClipboard),
    ("custom", ClickAction::Custom),
];

#[derive(Clone, Copy)]
enum HoverAction {
    Text,
    Item,
    Entity,
}

const HOVER_ACTIONS: [(&str, HoverAction); 3] = [
    ("show_text", HoverAction::Text),
    ("show_item", HoverAction::Item),
    ("show_entity", HoverAction::Entity),
];

pub fn decode_style<'a>(decoding: &Decoding, map: &'a Compound) -> DataResult<'a, Style> {
    let mut fields = Fields::new();
    let color = fields.take(optional_field(map, "color", color));
    let shadow_color = fields.take(optional_field(map, "shadow_color", argb_color));
    let bold = fields.take(optional_field(map, "bold", codec::boolean));
    let italic = fields.take(optional_field(map, "italic", codec::boolean));
    let underlined = fields.take(optional_field(map, "underlined", codec::boolean));
    let strikethrough = fields.take(optional_field(map, "strikethrough", codec::boolean));
    let obfuscated = fields.take(optional_field(map, "obfuscated", codec::boolean));
    let click_event = fields.take(optional_field(map, "click_event", |tag| click_event(decoding, tag)));
    let hover_event = fields.take(optional_field(map, "hover_event", |tag| hover_event(decoding, tag)));
    let insertion = fields.take(optional_field(map, "insertion", codec::string));
    let font = fields.take(optional_field(map, "font", identifier));
    fields.finish(|| {
        Some(Style {
            color: color?,
            shadow_color: shadow_color?,
            bold: bold?,
            italic: italic?,
            underlined: underlined?,
            strikethrough: strikethrough?,
            obfuscated: obfuscated?,
            click_event: click_event?,
            hover_event: hover_event?.map(Box::new),
            insertion: insertion?,
            font: font?,
        })
    })
}

pub fn identifier(tag: &Tag) -> DataResult<'_, String> {
    codec::string(tag).flat_map(|text| match identifiers::read(&text) {
        Ok(id) => DataResult::Success(id),
        Err(reason) => DataResult::error(move || format!("Not a valid resource location: {text} {reason}")),
    })
}

fn color(tag: &Tag) -> DataResult<'_, TextColor> {
    codec::string(tag).flat_map(|text| {
        if let Some(hex) = text.strip_prefix('#') {
            return match calcite_java::parse_hex_int(hex) {
                Some(value) if (0..=MAX_RGB).contains(&value) => DataResult::Success(TextColor::Rgb(value)),
                Some(_) => DataResult::error(move || format!("Color value out of range: {text}")),
                None => DataResult::error(move || format!("Invalid color value: {text}")),
            };
        }
        match NAMED_COLORS.iter().find(|name| **name == text) {
            Some(name) => DataResult::Success(TextColor::Named(name)),
            None => DataResult::error(move || format!("Invalid color name: {text}")),
        }
    })
}

fn argb_color<'a>(tag: &'a Tag) -> DataResult<'a, i32> {
    let vector = || {
        list(tag, codec::float)
            .flat_map(|values| fixed_size(values, COLOR_CHANNELS, "elements"))
            .map(|values| channel(values[3]) << 24 | channel(values[0]) << 16 | channel(values[1]) << 8 | channel(values[2]))
    };
    either(codec::int(tag), vector).map(Either::unwrap)
}

fn channel(value: f32) -> i32 {
    let scaled = value * CHANNEL_SCALE;
    let truncated = scaled as i32;
    let floor = if scaled < truncated as f32 { truncated - 1 } else { truncated };
    floor & 0xFF
}

fn fixed_size<'a, T>(mut values: Vec<T>, size: usize, kind: &'static str) -> DataResult<'a, Vec<T>> {
    if values.len() == size {
        return DataResult::Success(values);
    }
    let error = DataResult::error(move || format!("Input is not a list of {size} {kind}"));
    if values.len() < size {
        return error;
    }
    values.truncate(size);
    error.with_partial(values)
}

fn click_event<'a>(decoding: &Decoding, tag: &'a Tag) -> DataResult<'a, ClickEvent> {
    codec::map(tag).flat_map(|map| {
        field(map, ACTION, |tag| codec::string(tag).flat_map(click_action))
            .flat_map(|action| click_contents(decoding, action, map))
    })
}

fn click_action<'a>(name: String) -> DataResult<'a, ClickAction> {
    by_name(&CLICK_ACTIONS, name).flat_map(|action| match action {
        ClickAction::OpenFile => DataResult::fixed("Click event type not allowed: OPEN_FILE"),
        allowed => DataResult::Success(allowed),
    })
}

fn by_name<'a, T: Copy>(table: &[(&str, T)], name: String) -> DataResult<'a, T> {
    match table.iter().find(|(candidate, _)| *candidate == name) {
        Some((_, value)) => DataResult::Success(*value),
        None => DataResult::error(move || format!("Unknown element name: {name}")),
    }
}

fn click_contents<'a>(decoding: &Decoding, action: ClickAction, map: &'a Compound) -> DataResult<'a, ClickEvent> {
    match action {
        ClickAction::OpenUrl => field(map, "url", |tag| {
            codec::string(tag).flat_map(untrusted_uri)
        })
        .map(ClickEvent::OpenUrl),
        ClickAction::RunCommand => field(map, "command", chat_string).map(ClickEvent::RunCommand),
        ClickAction::SuggestCommand => field(map, "command", chat_string).map(ClickEvent::SuggestCommand),
        ClickAction::ChangePage => field(map, "page", |tag| {
            codec::int(tag).flat_map(|page| {
                if page >= 1 {
                    DataResult::Success(page)
                } else {
                    DataResult::error(move || format!("Value must be positive: {page}"))
                }
            })
        })
        .map(ClickEvent::ChangePage),
        ClickAction::CopyToClipboard => field(map, "value", codec::string).map(ClickEvent::CopyToClipboard),
        ClickAction::Custom => {
            let mut fields = Fields::new();
            let id = fields.take(field(map, "id", identifier));
            let payload = fields.take(optional_field(map, "payload", |tag| DataResult::Success(tag.clone())));
            fields.finish(|| {
                Some(ClickEvent::Custom {
                    id: id?,
                    payload: payload?,
                })
            })
        }
        ClickAction::ShowDialog => field(map, "dialog", |tag| dialog(decoding, tag)).map(ClickEvent::ShowDialog),
        ClickAction::OpenFile => DataResult::fixed("Click event type not allowed: OPEN_FILE"),
    }
}

fn dialog<'a>(decoding: &Decoding, tag: &'a Tag) -> DataResult<'a, Tag> {
    if !calcite_registries::installed() {
        return loading_dialog(decoding, tag);
    }
    if let DataResult::Success(id) = identifier(tag) {
        if calcite_data::entry_id(DIALOGS, &id).is_some() {
            return DataResult::Success(Tag::String(id));
        }
        return DataResult::error(move || format!("Failed to get element {id} from registry {DIALOGS}"));
    }
    match calcite_registries::decode_inline(DIALOGS, tag) {
        Ok(dialog) => DataResult::Success(dialog),
        Err(message) => DataResult::error(move || message),
    }
}

fn loading_dialog<'a>(decoding: &Decoding, tag: &'a Tag) -> DataResult<'a, Tag> {
    if let DataResult::Success(id) = identifier(tag) {
        decoding.name([(DIALOGS, id.clone())]);
        return DataResult::Success(Tag::String(id));
    }
    match calcite_registries::decode_referencing(DIALOGS, tag) {
        Ok((dialog, references)) => {
            decoding.name(references);
            DataResult::Success(dialog)
        }
        Err(message) => DataResult::error(move || message),
    }
}

fn chat_string(tag: &Tag) -> DataResult<'_, String> {
    codec::string(tag).flat_map(|text| {
        match text.chars().find(|&c| c < ' ' || c == DELETE || c == SECTION_SIGN) {
            Some(c) => DataResult::error(move || format!("Disallowed chat character: '{c}'")),
            None => DataResult::Success(text),
        }
    })
}

fn untrusted_uri<'a>(text: String) -> DataResult<'a, String> {
    match calcite_java::uri::untrusted_link_error(&text) {
        Some(message) => DataResult::error(move || message),
        None => DataResult::Success(text),
    }
}

fn hover_event<'a>(decoding: &Decoding, tag: &'a Tag) -> DataResult<'a, HoverEvent> {
    codec::map(tag).flat_map(|map| {
        field(map, ACTION, |tag| codec::string(tag).flat_map(|name| by_name(&HOVER_ACTIONS, name)))
            .flat_map(|action| hover_contents(decoding, action, map, tag))
    })
}

fn hover_contents<'a>(decoding: &Decoding, action: HoverAction, map: &'a Compound, tag: &'a Tag) -> DataResult<'a, HoverEvent> {
    match action {
        HoverAction::Text => field(map, "value", |tag| decode(decoding, tag)).map(HoverEvent::Text),
        HoverAction::Item => {
            let items = super::items::TextItems { decoding };
            calcite_items::ItemStack::decode_template_map(&items, tag).map(|stack| HoverEvent::Item(Box::new(stack)))
        }
        HoverAction::Entity => {
            let mut fields = Fields::new();
            let id = fields.take(field(map, "id", |tag| identifier(tag).flat_map(entity_type)));
            let uuid = fields.take(field(map, "uuid", lenient_uuid));
            let name = fields.take(optional_field(map, "name", |tag| decode(decoding, tag)));
            fields.finish(|| {
                Some(HoverEvent::Entity {
                    id: id?,
                    uuid: uuid?,
                    name: name?,
                })
            })
        }
    }
}

fn entity_type<'a>(id: String) -> DataResult<'a, String> {
    match registry(ENTITY_TYPES).and_then(|entries| entries.id_of(&id)) {
        Some(_) => DataResult::Success(id),
        None => DataResult::error(move || {
            format!("Unknown registry key in ResourceKey[minecraft:root / {ENTITY_TYPES}]: {id}")
        }),
    }
}

fn lenient_uuid<'a>(tag: &'a Tag) -> DataResult<'a, u128> {
    let ints = codec::int_stream(tag)
        .flat_map(|ints| fixed_size(ints, UUID_INTS, "ints"))
        .map(|ints| ints.iter().fold(0_u128, |uuid, part| uuid << 32 | u128::from(*part as u32)));
    let text = || {
        codec::string(tag).flat_map(|text| match parse_uuid(&text) {
            Ok(uuid) => DataResult::Success(uuid),
            Err(reason) => DataResult::error(move || format!("Invalid UUID {text}: {reason}")),
        })
    };
    either(ints, text).map(Either::unwrap)
}
