use calcite_codec::{DataResult, Either, either, json};
use calcite_java::float_to_string;
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;

use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::schema::{Custom, Dispatch, FLOAT, Kinds, Schema, case, required};
use crate::value::Value;

const CONSTANT: u16 = 0;
const UNIFORM: u16 = 1;
const CLAMPED_NORMAL: u16 = 2;
const TRAPEZOID: u16 = 3;

static DISPATCHED: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:float_provider_type"),
    cases: &[
        case("minecraft:constant", &Schema::Record(&[required("value", &FLOAT)])),
        case("minecraft:uniform", &Schema::Record(&[required("min_inclusive", &FLOAT), required("max_exclusive", &FLOAT)])),
        case("minecraft:clamped_normal", &Schema::Record(&[required("mean", &FLOAT), required("deviation", &FLOAT), required("min", &FLOAT), required("max", &FLOAT)])),
        case("minecraft:trapezoid", &Schema::Record(&[required("min", &FLOAT), required("max", &FLOAT), required("plateau", &FLOAT)])),
    ],
});

pub struct FloatProvider {
    min: Option<f32>,
    max: Option<f32>,
}

impl FloatProvider {
    pub const fn within(min: f32, max: f32) -> FloatProvider {
        FloatProvider { min: Some(min), max: Some(max) }
    }
}

pub static FLOAT_PROVIDER: Schema = Schema::Custom(&FloatProvider { min: None, max: None });
pub const NON_NEGATIVE_FLOAT_PROVIDER: Schema = Schema::Custom(&FloatProvider { min: Some(0.0), max: None });

pub fn bounds(value: &Value) -> (f32, f32) {
    let (kind, body) = value.case();
    match kind {
        CONSTANT => (body.at(0).float(), body.at(0).float()),
        CLAMPED_NORMAL => (body.at(2).float(), body.at(3).float()),
        _ => (body.at(0).float(), body.at(1).float()),
    }
}

pub fn sampled(value: &Value) -> calcite_data::FloatProvider {
    let (kind, body) = value.case();
    let float = |index: usize| body.at(index).float();
    match kind {
        CONSTANT => calcite_data::FloatProvider::Constant(float(0)),
        UNIFORM => calcite_data::FloatProvider::Uniform(float(0), float(1)),
        CLAMPED_NORMAL => calcite_data::FloatProvider::ClampedNormal { mean: float(0), deviation: float(1), min: float(2), max: float(3) },
        _ => calcite_data::FloatProvider::Trapezoid { min: float(0), max: float(1), plateau: float(2) },
    }
}

fn checked<'a>(value: Value) -> DataResult<'a, Value> {
    let (kind, body) = value.case();
    let float = |index: usize| body.at(index).float();
    let shown = |index: usize| float_to_string(float(index));
    let message = match kind {
        UNIFORM if float(1) <= float(0) => Some(format!("Max must be larger than min, min: {}, max: {}", shown(0), shown(1))),
        CLAMPED_NORMAL if float(3) < float(2) => Some(format!("Max must be larger than min: [{}, {}]", shown(2), shown(3))),
        TRAPEZOID if float(1) < float(0) => Some(format!("Max must be larger than min: [{}, {}]", shown(0), shown(1))),
        TRAPEZOID if float(2) > float(1) - float(0) => Some(format!("Plateau can at most be the full span: [{}, {}]", shown(0), shown(1))),
        _ => None,
    };
    match message {
        Some(message) => DataResult::error(move || message),
        None => DataResult::Success(value),
    }
}

impl FloatProvider {
    fn in_range<'a>(&self, value: Value) -> DataResult<'a, Value> {
        let (low, high) = bounds(&value);
        let range = format!("[{}-{}]", float_to_string(low), float_to_string(high));
        if let Some(min) = self.min.filter(|min| low < *min) {
            return DataResult::error(move || format!("Value provider too low: {} {range}", float_to_string(min)));
        }
        if let Some(max) = self.max.filter(|max| high > *max) {
            return DataResult::error(move || format!("Value provider too high: {} {range}", float_to_string(max)));
        }
        DataResult::Success(value)
    }
}

impl Custom for FloatProvider {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let constant = json::float(input).map(|value| Value::Case(CONSTANT, Box::new(Value::Record(vec![Some(Value::Float(value))]))));
        let dispatched = || decode(decoding, &DISPATCHED, input).flat_map(checked);
        either(constant, dispatched).map(Either::unwrap).flat_map(|value| self.in_range(value))
    }

    fn encode(&self, value: &Value) -> Tag {
        match value.case() {
            (CONSTANT, body) => Tag::Float(body.at(0).float()),
            _ => encode(&DISPATCHED, value),
        }
    }
}
