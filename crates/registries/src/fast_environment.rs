use std::sync::Arc;

use calcite_data::{
    AttributeEntry, AttributeTrack, BedBehavior, BedTime, Easing, EnvValue, EnvironmentAttributeData, Operation, SpawnCost, SpawnCount, SpawnSettings, Spawner, TriState,
    entity_type_id, environment_attributes, mob_category,
};
use calcite_nbt::Tag;

use crate::codecs::attribute_values::value_schema;
use crate::encode::encode;
use crate::value::Value;

const MOON_PHASES: [&str; 8] = ["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"];

fn attribute_index(name: &str) -> usize {
    environment_attributes().iter().position(|data| data.name == name).unwrap_or_else(|| panic!("{name} is an environment attribute"))
}

fn floats<const N: usize>(value: &Value) -> [f32; N] {
    let channels: Vec<f32> = value.items().iter().map(Value::float).collect();
    channels.try_into().unwrap_or_else(|_| panic!("a color has {N} channels"))
}

fn bed_time(value: &Value) -> BedTime {
    match value.text() {
        "always" => BedTime::Always,
        "when_dark" => BedTime::WhenDark,
        _ => BedTime::Never,
    }
}

fn bed(rule: &Value) -> BedBehavior {
    BedBehavior {
        can_sleep: bed_time(rule.at(0)),
        can_set_spawn: bed_time(rule.at(1)),
        destroy_on_use: rule.at(2).boolean(),
        destroy_on_leave: rule.at(3).boolean(),
        error_message: rule.field(4).map(|message| &*Box::leak(Box::new(message.nbt().clone()))),
    }
}

fn tri_state(value: &Value) -> TriState {
    match value.text() {
        "true" => TriState::True,
        "false" => TriState::False,
        _ => TriState::Default,
    }
}

fn spawn_count(provider: &Value) -> SpawnCount {
    crate::codecs::int_providers::int_provider(provider)
}

fn entity_type(value: &Value) -> u16 {
    let name = value.text();
    entity_type_id(name).unwrap_or_else(|| panic!("{name} is an entity type")) as u16
}

fn spawner(entry: &Value) -> Spawner {
    let data = entry.at(0);
    Spawner::new(entity_type(data.at(0)), spawn_count(data.at(1)), entry.at(1).int())
}

fn spawn_settings(value: &Value) -> SpawnSettings {
    let (Value::Map(categories), Value::Map(costs)) = (value.at(0), value.at(1)) else {
        panic!("mob spawn settings hold two maps");
    };
    let mut categories: Vec<(usize, Vec<Spawner>)> = categories
        .iter()
        .map(|(category, spawners)| {
            let name = category.text();
            let index = mob_category(name).unwrap_or_else(|| panic!("{name} is a mob category"));
            (index, spawners.items().iter().map(spawner).collect())
        })
        .collect();
    categories.sort_by_key(|(index, _)| *index);
    let mut costs: Vec<SpawnCost> = costs
        .iter()
        .map(|(entity, cost)| SpawnCost { entity_type: entity_type(entity), energy_budget: cost.at(0).double(), charge: cost.at(1).double() })
        .collect();
    costs.sort_by_key(|cost| cost.entity_type);
    SpawnSettings { categories, costs }
}

fn particles(value: &Value) -> EnvValue {
    let schema = crate::codecs::particles::PARTICLE;
    let entries: Vec<(Tag, f32)> = value.items().iter().map(|entry| (encode(&schema, entry.at(0)), entry.at(1).float())).collect();
    EnvValue::Particles(entries.into())
}

pub fn env_value(data: &EnvironmentAttributeData, value: &Value) -> EnvValue {
    match data.kind {
        "minecraft:boolean" => EnvValue::Bool(value.boolean()),
        "minecraft:tri_state" => EnvValue::TriState(tri_state(value)),
        "minecraft:float" | "minecraft:angle_degrees" => EnvValue::Float(value.float()),
        "minecraft:rgb_color" => EnvValue::Rgb(floats(value)),
        "minecraft:argb_color" => EnvValue::Argb(floats(value)),
        "minecraft:integer" => EnvValue::Int(value.int()),
        "minecraft:moon_phase" => EnvValue::MoonPhase(MOON_PHASES.iter().position(|phase| *phase == value.text()).unwrap_or(0) as u8),
        "minecraft:activity" => EnvValue::Activity(value.text().to_owned().leak()),
        "minecraft:bed_rule" => EnvValue::BedRule(bed(value)),
        "minecraft:ambient_particles" => particles(value),
        "minecraft:mob_spawn_settings" => EnvValue::Spawns(Arc::new(spawn_settings(value))),
        kind => EnvValue::Opaque(Arc::new(encode(value_schema(kind), value).into_java_order())),
    }
}

pub fn argument(data: &EnvironmentAttributeData, operation: Operation, value: &Value) -> EnvValue {
    match (data.kind, operation) {
        (_, Operation::Override | Operation::Append | Operation::Overlay) => env_value(data, value),
        ("minecraft:float" | "minecraft:angle_degrees", Operation::AlphaBlend) => EnvValue::FloatAlpha(value.at(0).float(), value.at(1).float()),
        (_, Operation::BlendToGray) => EnvValue::GrayBlend(value.at(0).float(), value.at(1).float()),
        ("minecraft:rgb_color", Operation::AlphaBlend) | ("minecraft:argb_color", Operation::AlphaBlend | Operation::Multiply) => EnvValue::Argb(floats(value)),
        ("minecraft:rgb_color" | "minecraft:argb_color", _) => EnvValue::Rgb(floats(value)),
        ("minecraft:boolean", _) => EnvValue::Bool(value.boolean()),
        ("minecraft:integer", _) => EnvValue::Int(value.int()),
        _ => EnvValue::Float(value.float()),
    }
}

fn operation(name: &str) -> Operation {
    Operation::named(name).unwrap_or_else(|| panic!("{name} is a modifier operation"))
}

pub fn attribute_map(attributes: &Value) -> Vec<AttributeEntry> {
    let Value::Map(entries) = attributes else {
        return Vec::new();
    };
    entries
        .iter()
        .map(|(key, entry)| {
            let attribute = attribute_index(key.text());
            let data = &environment_attributes()[attribute];
            let (operation, argument) = match entry {
                Value::First(value) => (Operation::Override, env_value(data, value)),
                Value::Second(full) => {
                    let operation = operation(full.at(0).text());
                    (operation, argument(data, operation, full.at(1)))
                }
                other => panic!("an attribute entry decodes to an override or a modifier, not {other:?}"),
            };
            AttributeEntry { attribute, operation, argument }
        })
        .collect()
}

fn easing(value: &Value) -> Easing {
    match value {
        Value::String(name) => Easing::Named(name.clone().leak()),
        controls => Easing::Bezier(floats(controls)),
    }
}

pub fn tracks(tracks: &Value) -> Vec<AttributeTrack> {
    let Value::Map(entries) = tracks else {
        return Vec::new();
    };
    entries
        .iter()
        .map(|(key, track)| {
            let attribute = attribute_index(key.text());
            let data = &environment_attributes()[attribute];
            let operation = operation(track.at(0).text());
            let keyframes = track.at(1).items().iter().map(|keyframe| (keyframe.at(0).int(), argument(data, operation, keyframe.at(1)))).collect();
            AttributeTrack { attribute, operation, keyframes, easing: easing(track.at(2)) }
        })
        .collect()
}

pub fn default_value(data: &'static EnvironmentAttributeData) -> EnvValue {
    let json = calcite_java::json::parse_strict(data.default).unwrap_or_else(|_| panic!("the extracted default of {} is JSON", data.name));
    match crate::codecs::attributes::attribute_value(&crate::decode::Decoding::detached(), data, &json) {
        calcite_codec::DataResult::Success(value) => env_value(data, &value),
        calcite_codec::DataResult::Error(..) => panic!("the extracted default of {} decodes", data.name),
    }
}

pub fn decode_attribute(input: &calcite_java::json::JsonElement) -> calcite_codec::DataResult<'_, usize> {
    crate::references::identifier(input).flat_map(crate::codecs::attributes::attribute).map(|data| attribute_index(data.name))
}

pub fn decode_attribute_value(attribute: usize, input: &calcite_java::json::JsonElement) -> calcite_codec::DataResult<'_, EnvValue> {
    let data = &environment_attributes()[attribute];
    crate::codecs::attributes::attribute_value(&crate::decode::Decoding::detached(), data, input).map(|value| env_value(data, &value))
}
