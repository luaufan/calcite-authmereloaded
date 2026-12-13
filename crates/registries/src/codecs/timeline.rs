use std::collections::HashSet;

use calcite_codec::{DataResult, Either, Fields, either, json};
use calcite_data::{EnvironmentAttributeData, environment_attribute};
use calcite_java::json::JsonElement;
use calcite_nbt::{Compound, Tag};

use super::attribute_values::{argument_schema, value_schema};
use super::attributes::{attribute, operation, ranged};
use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::load::{LoadError, LoadedRegistry, Validation};
use crate::references::identifier;
use crate::schema::{Custom, FLOAT, NON_NEGATIVE_INT, POSITIVE_INT, Preset, Schema, defaulted, fixed_reference, optional, required, filtered};
use crate::value::Value;

const STATE_EXCEPTION: &str = "java.lang.IllegalStateException";
const EASINGS: [&str; 32] = [
    "constant", "linear", "in_back", "in_bounce", "in_circ", "in_cubic", "in_elastic", "in_expo", "in_quad", "in_quart", "in_quint", "in_sine", "in_out_back", "in_out_bounce",
    "in_out_circ", "in_out_cubic", "in_out_elastic", "in_out_expo", "in_out_quad", "in_out_quart", "in_out_quint", "in_out_sine", "out_back", "out_bounce", "out_circ", "out_cubic",
    "out_elastic", "out_expo", "out_quad", "out_quart", "out_quint", "out_sine",
];
const CONTROLS: Schema = Schema::List(crate::schema::ListShape { element: &FLOAT, min: 4, max: 4 });
const MARKER_INFO_FULL: Schema = Schema::Record(&[required("ticks", &NON_NEGATIVE_INT), defaulted("show_in_commands", &Schema::Bool, Preset::Bool(false))]);
const CLOCK: Schema = fixed_reference("minecraft:world_clock");

pub struct Easing;

impl Easing {
    fn bezier<'a>(decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        json::map(input).flat_map(move |members| {
            json::field(members, "cubic_bezier", |controls| decode(decoding, &CONTROLS, controls)).flat_map(|controls| {
                let x = |index: usize| controls.items()[index].float();
                if !(0.0..=1.0).contains(&x(0)) {
                    return DataResult::fixed("x1 must be in range [0; 1]");
                }
                if !(0.0..=1.0).contains(&x(2)) {
                    return DataResult::fixed("x2 must be in range [0; 1]");
                }
                DataResult::Success(controls)
            })
        })
    }
}

impl Custom for Easing {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let named = json::string(input).flat_map(|name| match EASINGS.contains(&name) {
            true => DataResult::Success(Value::String(name.to_owned())),
            false => DataResult::error(move || format!("Unknown element id: {name}")),
        });
        either(named, || Easing::bezier(decoding, input)).map(Either::unwrap)
    }

    fn encode(&self, value: &Value) -> Tag {
        match value {
            Value::String(name) => Tag::String(name.clone()),
            controls => {
                let mut compound = Compound::new();
                compound.insert("cubic_bezier".to_owned(), encode(&CONTROLS, controls));
                Tag::Compound(compound)
            }
        }
    }
}

const EASING: Schema = Schema::Custom(&Easing);

fn keyframe_problem(keyframes: &[Value]) -> Option<String> {
    if keyframes.is_empty() {
        return Some("Keyframes must not be empty".to_owned());
    }
    let ticks: Vec<i32> = keyframes.iter().map(|keyframe| keyframe.at(0).int()).collect();
    if ticks.windows(2).any(|pair| pair[0] > pair[1]) {
        return Some("Keyframes must be ordered by ticks field".to_owned());
    }
    if ticks.len() > 1 {
        let (mut repeats, mut last) = (0, *ticks.last().expect("non-empty"));
        for &tick in &ticks {
            if tick == last {
                repeats += 1;
                if repeats > 2 {
                    return Some(format!("More than 2 keyframes on same tick: {tick}"));
                }
            } else {
                repeats = 0;
            }
            last = tick;
        }
    }
    None
}

fn keyframe<'a>(decoding: &Decoding, data: &'static EnvironmentAttributeData, operation: &'static str, input: &'a JsonElement) -> DataResult<'a, Value> {
    json::map(input).flat_map(move |members| {
        let mut fields = Fields::new();
        let ticks = fields.take(json::field(members, "ticks", |ticks| decode(decoding, &NON_NEGATIVE_INT, ticks)));
        let value = fields.take(json::field(members, "value", |value| match operation {
            "override" => decode(decoding, value_schema(data.kind), value).flat_map(move |value| ranged(data, value)),
            _ => decode(decoding, argument_schema(data.kind, operation).expect("the operation was checked"), value),
        }));
        fields.finish(|| Some(Value::Record(vec![ticks, value])))
    })
}

fn track<'a>(decoding: &Decoding, data: &'static EnvironmentAttributeData, input: &'a JsonElement) -> DataResult<'a, Value> {
    json::map(input).flat_map(move |members| {
        let operation = match json::get(members, "modifier") {
            None => DataResult::Success("override"),
            Some(kind) => operation(data, kind),
        };
        operation.flat_map(move |operation| {
            let mut fields = Fields::new();
            let keyframes = fields.take(json::field(members, "keyframes", |list| {
                json::list(list, |item| keyframe(decoding, data, operation, item)).flat_map(|keyframes| match keyframe_problem(&keyframes) {
                    Some(problem) => DataResult::error(move || problem),
                    None => DataResult::Success(Value::List(keyframes)),
                })
            }));
            let ease = fields.take(json::defaulted_field(members, "ease", || Value::String("linear".to_owned()), |ease| decode(decoding, &EASING, ease)));
            fields.finish(|| Some(Value::Record(vec![Some(Value::String(operation.to_owned())), keyframes, ease])))
        })
    })
}

fn encode_track(data: &EnvironmentAttributeData, value: &Value) -> Tag {
    let operation = value.at(0).text();
    let argument = if operation == "override" { value_schema(data.kind) } else { argument_schema(data.kind, operation).expect("a decoded track has an argument") };
    let mut compound = Compound::new();
    if operation != "override" {
        compound.insert("modifier".to_owned(), Tag::String(operation.to_owned()));
    }
    let keyframes = value.at(1).items().iter().map(|keyframe| {
        let mut entry = Compound::new();
        entry.insert("ticks".to_owned(), Tag::Int(keyframe.at(0).int()));
        entry.insert("value".to_owned(), encode(argument, keyframe.at(1)));
        Tag::Compound(entry)
    });
    compound.insert("keyframes".to_owned(), Tag::List(keyframes.collect()));
    if value.at(2) != &Value::String("linear".to_owned()) {
        compound.insert("ease".to_owned(), encode(&EASING, value.at(2)));
    }
    Tag::Compound(compound)
}

pub struct Tracks {
    network: bool,
}

impl Custom for Tracks {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        json::map(input).flat_map(|members| {
            let mut results = Fields::new();
            let mut entries = Vec::new();
            for (key, value) in members {
                let Some(data) = results.take(identifier(&JsonElement::String(key.clone())).detach().flat_map(attribute)) else {
                    continue;
                };
                if let Some(track) = results.take(track(decoding, data, value)) {
                    entries.push((Value::String(data.name.to_owned()), track));
                }
            }
            results.finish(|| Some(Value::Map(entries)))
        })
    }

    fn encode(&self, value: &Value) -> Tag {
        let Value::Map(entries) = value else {
            panic!("timeline tracks decode to a map");
        };
        let mut compound = Compound::new();
        for (name, track) in entries {
            let data = environment_attribute(name.text()).expect("decoded attributes exist");
            if !self.network || data.syncable {
                compound.insert(name.text().to_owned(), encode_track(data, track));
            }
        }
        Tag::Compound(compound)
    }
}

pub struct MarkerInfo;

impl Custom for MarkerInfo {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let plain = json::int(input).flat_map(|ticks| match ticks >= 0 {
            true => DataResult::Success(Value::Record(vec![Some(Value::Int(ticks)), Some(Value::Bool(false))])),
            false => DataResult::error(move || format!("Value must be non-negative: {ticks}")),
        });
        either(plain, || decode(decoding, &MARKER_INFO_FULL, input)).map(Either::unwrap)
    }

    fn encode(&self, value: &Value) -> Tag {
        match value.at(1).boolean() {
            true => encode(&MARKER_INFO_FULL, value),
            false => Tag::Int(value.at(0).int()),
        }
    }
}

const MARKERS: Schema = Schema::Map(&Schema::Identifier, &Schema::Custom(&MarkerInfo));
const EMPTY_MAP: Preset = Preset::Built(|| Value::Map(Vec::new()));
const DIRECT_FIELDS: Schema = Schema::Record(&[
    required("clock", &CLOCK),
    optional("period_ticks", &POSITIVE_INT),
    defaulted("tracks", &Schema::Custom(&Tracks { network: false }), EMPTY_MAP),
    defaulted("time_markers", &MARKERS, EMPTY_MAP),
]);
const NETWORK_FIELDS: Schema = Schema::Record(&[
    required("clock", &CLOCK),
    optional("period_ticks", &POSITIVE_INT),
    filtered("tracks", &Schema::Custom(&Tracks { network: true }), EMPTY_MAP),
    defaulted("time_markers", &MARKERS, EMPTY_MAP),
]);

fn entries(value: &Value) -> &[(Value, Value)] {
    match value {
        Value::Map(entries) => entries,
        _ => &[],
    }
}

fn period_problems(timeline: &Value) -> Vec<String> {
    let Some(period) = timeline.field(1).map(Value::int) else {
        return Vec::new();
    };
    for (marker, info) in entries(timeline.at(3)) {
        let ticks = info.at(0).int();
        if ticks < 0 || ticks >= period {
            return vec![format!("Time Marker ResourceKey[minecraft:clock_time_marker / {}] must be in range [0; {period})", marker.text())];
        }
    }
    let mut problems = Vec::new();
    for (_, track) in entries(timeline.at(2)) {
        if let Some(keyframe) = track.at(1).items().iter().find(|keyframe| !(0..=period).contains(&keyframe.at(0).int())) {
            problems.push(format!("Keyframe at tick {} must be in range [0; {period}]", keyframe.at(0).int()));
        }
    }
    problems
}

pub struct Timeline {
    fields: &'static Schema,
}

pub const TIMELINE: Schema = Schema::Custom(&Timeline { fields: &DIRECT_FIELDS });
pub const TIMELINE_NETWORK: Schema = Schema::Custom(&Timeline { fields: &NETWORK_FIELDS });

impl Custom for Timeline {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        decode(decoding, self.fields, input).flat_map(|timeline| {
            let problems = period_problems(&timeline);
            if problems.is_empty() {
                return DataResult::Success(timeline);
            }
            DataResult::Error(calcite_codec::Message::new(move || problems.join("; ")), Some(timeline))
        })
    }

    fn encode(&self, value: &Value) -> Tag {
        encode(self.fields, value)
    }
}

pub fn validate_timelines(registry: &LoadedRegistry, _: &Validation) -> Vec<LoadError> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut errors = Vec::new();
    for entry in &registry.entries {
        let timeline = &entry.value;
        let clock = timeline.at(0).text();
        for (marker, _) in entries(timeline.at(3)) {
            if !seen.insert((clock.to_owned(), marker.text().to_owned())) {
                let message = format!("{STATE_EXCEPTION}: ResourceKey[minecraft:clock_time_marker / {}] was defined multiple times in {clock}", marker.text());
                errors.push(LoadError { registry: registry.data.name.to_owned(), element: entry.id.clone(), exception: vec![message] });
            }
        }
    }
    errors
}
