use calcite_codec::{DataResult, Either, either, json};
use calcite_java::json::JsonElement;
use calcite_nbt::{Compound, Tag};

use super::colors::{ARGB, RGB};
use super::common::SOUND_EVENT;
use super::int_providers::INT_PROVIDER;
use super::particles::PARTICLE;
use super::promoted::Promoted;
use crate::decode::{Decoding, decode};
use crate::schema::{Custom, DOUBLE, FLOAT, INT, NON_NEGATIVE_INT, Preset, Schema, by_name, codec_float_range, defaulted, inline, list, optional, required};
use crate::value::Value;

const UNIT_FLOAT: Schema = codec_float_range(0.0, 1.0);
const RGB_COLOR: Schema = Schema::Custom(&RGB);
const ARGB_COLOR: Schema = Schema::Custom(&ARGB);
const MOON_PHASES: Schema = Schema::Enum(&["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"]);
const ACTIVITY: Schema = by_name("minecraft:activity");
const BED_RULES: Schema = Schema::Enum(&["always", "when_dark", "never"]);
const BED_RULE: Schema = Schema::Record(&[
    required("can_sleep", &BED_RULES),
    required("can_set_spawn", &BED_RULES),
    defaulted("destroy_on_use", &Schema::Bool, Preset::Bool(false)),
    defaulted("destroy_on_leave", &Schema::Bool, Preset::Bool(false)),
    optional("error_message", &Schema::Text),
]);
const AMBIENT_PARTICLE: Schema = Schema::Record(&[required("particle", &PARTICLE), required("probability", &UNIT_FLOAT)]);
const AMBIENT_PARTICLES: Schema = list(&AMBIENT_PARTICLE);
const MUSIC: Schema = Schema::Record(&[
    required("sound", &SOUND_EVENT),
    required("min_delay", &NON_NEGATIVE_INT),
    required("max_delay", &NON_NEGATIVE_INT),
    defaulted("replace_current_music", &Schema::Bool, Preset::Bool(false)),
]);
const BACKGROUND_MUSIC: Schema = Schema::Record(&[optional("default", &MUSIC), optional("creative", &MUSIC), optional("underwater", &MUSIC)]);
const MOOD: Schema = Schema::Record(&[
    required("sound", &SOUND_EVENT),
    required("tick_delay", &INT),
    required("block_search_extent", &INT),
    required("offset", &DOUBLE),
]);
const ADDITION: Schema = Schema::Record(&[required("sound", &SOUND_EVENT), required("tick_chance", &DOUBLE)]);
const ADDITIONS: Schema = Schema::Compact(&ADDITION);
const AMBIENT_SOUNDS: Schema = Schema::Record(&[optional("loop", &SOUND_EVENT), optional("mood", &MOOD), defaulted("additions", &ADDITIONS, Preset::EmptyList)]);
const BLEND_TO_GRAY: Schema = Schema::Record(&[required("brightness", &UNIT_FLOAT), required("factor", &UNIT_FLOAT)]);
const FLOAT_WITH_ALPHA_FULL: Schema = Schema::Record(&[required("value", &FLOAT), defaulted("alpha", &UNIT_FLOAT, Preset::Float(1.0))]);
const FLOAT_WITH_ALPHA: Schema = Schema::Custom(&FloatWithAlpha);
const TRI_STATE: Schema = Schema::Custom(&TriState);
pub const MOB_CATEGORIES: Schema = Schema::Enum(&["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"]);
const ENTITY_TYPE: Schema = by_name("minecraft:entity_type");
const SPAWNER: Schema = Schema::Record(&[required("type", &ENTITY_TYPE), required("count", &INT_PROVIDER)]);
const WEIGHTED_SPAWNER: Schema = Schema::Record(&[inline(&SPAWNER), required("weight", &NON_NEGATIVE_INT)]);
pub const SPAWNERS: Schema = list(&WEIGHTED_SPAWNER);
const PROMOTED_SPAWNERS: Schema = Schema::Custom(&Promoted { schema: &SPAWNERS, prefix: "Spawn data: " });
const SPAWN_COST: Schema = Schema::Record(&[required("energy_budget", &DOUBLE), required("charge", &DOUBLE)]);
const MOB_SPAWN_SETTINGS: Schema = Schema::Record(&[
    required("spawns_by_category", &Schema::Map(&MOB_CATEGORIES, &PROMOTED_SPAWNERS)),
    required("spawn_costs", &Schema::Map(&ENTITY_TYPE, &SPAWN_COST)),
]);

pub struct TriState;

impl Custom for TriState {
    fn decode<'a>(&self, _: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let names = || {
            json::string(input).flat_map(|name| match name {
                "true" | "false" | "default" => DataResult::Success(Value::String(name.to_owned())),
                _ => DataResult::error(move || format!("Unknown element name: {name}")),
            })
        };
        either(json::boolean(input).map(|flag| Value::String(flag.to_string())), names).map(Either::unwrap)
    }

    fn encode(&self, value: &Value) -> Tag {
        match value.text() {
            "true" => Tag::Byte(1),
            "false" => Tag::Byte(0),
            other => Tag::String(other.to_owned()),
        }
    }
}

pub struct FloatWithAlpha;

impl Custom for FloatWithAlpha {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let full = || decode(decoding, &FLOAT_WITH_ALPHA_FULL, input);
        either(json::float(input), full).map(|found| match found {
            Either::Left(value) => Value::Record(vec![Some(Value::Float(value)), Some(Value::Float(1.0))]),
            Either::Right(record) => record,
        })
    }

    fn encode(&self, value: &Value) -> Tag {
        if value.at(1).float() == 1.0 {
            return Tag::Float(value.at(0).float());
        }
        let mut compound = Compound::new();
        compound.insert("value".to_owned(), Tag::Float(value.at(0).float()));
        compound.insert("alpha".to_owned(), Tag::Float(value.at(1).float()));
        Tag::Compound(compound)
    }
}

pub fn value_schema(kind: &str) -> &'static Schema {
    match kind {
        "minecraft:boolean" => &Schema::Bool,
        "minecraft:tri_state" => &TRI_STATE,
        "minecraft:float" | "minecraft:angle_degrees" => &FLOAT,
        "minecraft:rgb_color" => &RGB_COLOR,
        "minecraft:argb_color" => &ARGB_COLOR,
        "minecraft:integer" => &INT,
        "minecraft:moon_phase" => &MOON_PHASES,
        "minecraft:activity" => &ACTIVITY,
        "minecraft:bed_rule" => &BED_RULE,
        "minecraft:particle" => &PARTICLE,
        "minecraft:ambient_particles" => &AMBIENT_PARTICLES,
        "minecraft:background_music" => &BACKGROUND_MUSIC,
        "minecraft:ambient_sounds" => &AMBIENT_SOUNDS,
        _ => &MOB_SPAWN_SETTINGS,
    }
}

pub fn argument_schema(kind: &str, operation: &str) -> Option<&'static Schema> {
    match (kind, operation) {
        ("minecraft:boolean", "and" | "nand" | "or" | "nor" | "xor" | "xnor") => Some(&Schema::Bool),
        ("minecraft:float" | "minecraft:angle_degrees", "alpha_blend") => Some(&FLOAT_WITH_ALPHA),
        ("minecraft:float" | "minecraft:angle_degrees", "add" | "subtract" | "multiply" | "minimum" | "maximum") => Some(&FLOAT),
        ("minecraft:rgb_color", "add" | "subtract" | "multiply") | ("minecraft:argb_color", "add" | "subtract") => Some(&RGB_COLOR),
        ("minecraft:rgb_color", "alpha_blend") | ("minecraft:argb_color", "alpha_blend" | "multiply") => Some(&ARGB_COLOR),
        ("minecraft:rgb_color" | "minecraft:argb_color", "blend_to_gray") => Some(&BLEND_TO_GRAY),
        ("minecraft:integer", "add" | "subtract" | "multiply" | "minimum" | "maximum") => Some(&INT),
        ("minecraft:ambient_particles", "append") => Some(&AMBIENT_PARTICLES),
        ("minecraft:mob_spawn_settings", "overlay") => Some(&MOB_SPAWN_SETTINGS),
        _ => None,
    }
}
