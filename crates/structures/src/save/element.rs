use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use calcite_nbt::{Compound, Tag};
use calcite_worldgen::tables::structures::saved_element;
use calcite_worldgen::template::template_name;

use super::names::{PROJECTIONS, name_of};
use crate::definition::{ElementDef, pools};

const EMPTY: &str = "minecraft:empty_pool_element";
const SINGLE: &str = "minecraft:single_pool_element";
const LEGACY_SINGLE: &str = "minecraft:legacy_single_pool_element";
const FEATURE: &str = "minecraft:feature_pool_element";
const LIST: &str = "minecraft:list_pool_element";

fn string(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

fn liquid_settings(apply: bool) -> &'static str {
    if apply { "apply_waterlogging" } else { "ignore_waterlogging" }
}

pub fn encode(element: &ElementDef) -> Compound {
    let mut tag = Compound::new();
    let mut put = |key: &str, value: Tag| {
        tag.insert(key.to_owned(), value);
    };
    match element {
        ElementDef::Empty => put("element_type", string(EMPTY)),
        ElementDef::Single { template, legacy, projection, processors_tag, override_waterlogging, .. } => {
            put("element_type", string(if *legacy { LEGACY_SINGLE } else { SINGLE }));
            put("location", string(template_name(*template)));
            put("processors", (*processors_tag).clone());
            put("projection", string(name_of(&PROJECTIONS, *projection)));
            if let Some(apply) = override_waterlogging {
                put("override_liquid_settings", string(liquid_settings(*apply)));
            }
        }
        ElementDef::Feature { feature_tag, projection, .. } => {
            put("element_type", string(FEATURE));
            put("feature", (*feature_tag).clone());
            put("projection", string(name_of(&PROJECTIONS, *projection)));
        }
        ElementDef::List { elements, projection, .. } => {
            put("element_type", string(LIST));
            put("elements", Tag::List(elements.iter().map(|inner| Tag::Compound(encode(inner))).collect()));
            put("projection", string(name_of(&PROJECTIONS, *projection)));
        }
    }
    if let Some(constraint) = element.corner_constraint() {
        put("corner_constraint", constraint.tag.clone());
    }
    tag
}

pub struct Read {
    pub element: Option<&'static ElementDef>,
    pub error: Option<String>,
}

fn has_empty_list(element: &ElementDef) -> bool {
    match element {
        ElementDef::List { elements, .. } => elements.is_empty() || elements.iter().any(has_empty_list),
        _ => false,
    }
}

fn read(tag: &Tag) -> (Option<&'static ElementDef>, Option<String>) {
    let (element, error) = saved_element(tag);
    match element {
        Some(element) if has_empty_list(element) => (None, None),
        element => (element, error.map(|error| format!("Failed to read field (pool_element={tag}): {error}"))),
    }
}

pub fn decode(tag: &Tag) -> Read {
    static REGISTERED: OnceLock<HashMap<String, &'static ElementDef>> = OnceLock::new();
    static SAVED: LazyLock<Mutex<HashMap<String, (Option<&'static ElementDef>, Option<String>)>>> = LazyLock::new(Mutex::default);
    let registered = REGISTERED.get_or_init(|| pools().iter().flat_map(|pool| pool.elements).map(|element| (encode(element).to_string(), element)).collect());
    let text = tag.to_string();
    if let Some(element) = registered.get(&text) {
        return Read { element: Some(element), error: None };
    }
    let mut saved = SAVED.lock().expect("no thread panics while it holds the saved pool elements");
    let (element, error) = saved.entry(text).or_insert_with(|| read(tag)).clone();
    Read { element, error }
}
