use calcite_codec::{DataResult, Either, Fields, Message, either, json};
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;

use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::schema::{Custom, Schema};
use crate::value::Value;

const UNORDERED: &str = "min_inclusive must be less than or equal to max_inclusive";

pub struct InclusiveRange {
    pub min: i32,
    pub max: i32,
}

fn pair(input: &JsonElement) -> DataResult<'_, (i32, i32)> {
    let array = || {
        json::list(input, json::int).flat_map(|items| match items.len() {
            2 => DataResult::Success((items[0], items[1])),
            size if size > 2 => DataResult::Error(calcite_codec::Message::new(|| "Input is not a list of 2 elements".to_owned()), Some((items[0], items[1]))),
            _ => DataResult::fixed("Input is not a list of 2 elements"),
        })
    };
    let object = || {
        json::map(input).flat_map(|members| {
            let mut fields = Fields::new();
            let min = fields.take(json::field(members, "min_inclusive", json::int));
            let max = fields.take(json::field(members, "max_inclusive", json::int));
            fields.finish(|| Some((min?, max?)))
        })
    };
    either(array(), object).map(Either::unwrap)
}

fn ordered<'a>((min, max): (i32, i32)) -> DataResult<'a, (i32, i32)> {
    if min <= max { DataResult::Success((min, max)) } else { DataResult::fixed("min_inclusive must be less than or equal to max_inclusive") }
}

impl Custom for InclusiveRange {
    fn decode<'a>(&self, _: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let (low, high) = (self.min, self.max);
        let single = json::int(input).map(|value| (value, value));
        either(single, || pair(input)).map(Either::unwrap).flat_map(ordered).flat_map(move |(min, max)| {
            if min < low {
                return DataResult::error(move || format!("Range limit too low, expected at least {low} [{min}-{max}]"));
            }
            if max > high {
                return DataResult::error(move || format!("Range limit too high, expected at most {high} [{min}-{max}]"));
            }
            DataResult::Success(Value::List(vec![Value::Int(min), Value::Int(max)]))
        })
    }

    fn encode(&self, value: &Value) -> Tag {
        let (min, max) = (value.items()[0].int(), value.items()[1].int());
        if min == max { Tag::Int(min) } else { Tag::List(vec![Tag::Int(min), Tag::Int(max)]) }
    }
}

pub struct Interval {
    pub point: &'static Schema,
}

fn ordered_points(min: &Value, max: &Value) -> bool {
    match (min, max) {
        (Value::Int(min), Value::Int(max)) => min <= max,
        (Value::Double(min), Value::Double(max)) => min.total_cmp(max).is_le(),
        other => panic!("{other:?} are not interval points"),
    }
}

fn same_point(min: &Value, max: &Value) -> bool {
    match (min, max) {
        (Value::Double(min), Value::Double(max)) => min.to_bits() == max.to_bits() || (min.is_nan() && max.is_nan()),
        _ => min == max,
    }
}

fn interval<'a>(min: Value, max: Value) -> DataResult<'a, (Value, Value)> {
    if ordered_points(&min, &max) { DataResult::Success((min, max)) } else { DataResult::fixed(UNORDERED) }
}

impl Interval {
    fn array<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, (Value, Value)> {
        json::list(input, |item| decode(decoding, self.point, item)).flat_map(|mut items| match items.len() {
            2 => {
                let max = items.pop().expect("two points");
                interval(items.pop().expect("two points"), max)
            }
            size if size > 2 => {
                items.truncate(2);
                let max = items.pop().expect("two points");
                let min = items.pop().expect("two points");
                DataResult::Error(Message::new(|| "Input is not a list of 2 elements".to_owned()), Some((min, max))).flat_map(|(min, max)| interval(min, max))
            }
            _ => DataResult::fixed("Input is not a list of 2 elements"),
        })
    }

    fn object<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, (Value, Value)> {
        json::map(input)
            .flat_map(|members| {
                let mut fields = Fields::new();
                let min = fields.take(json::field(members, "min_inclusive", |value| decode(decoding, self.point, value)));
                let max = fields.take(json::field(members, "max_inclusive", |value| decode(decoding, self.point, value)));
                fields.finish(|| Some((min?, max?)))
            })
            .flat_map(|(min, max)| interval(min, max))
    }
}

impl Custom for Interval {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let single = decode(decoding, self.point, input);
        let ranged = || either(self.array(decoding, input), || self.object(decoding, input)).map(Either::unwrap);
        either(single, ranged).flat_map(|chosen| match chosen {
            Either::Left(point) => interval(point.clone(), point),
            Either::Right(range) => DataResult::Success(range),
        })
        .map(|(min, max)| Value::List(vec![min, max]))
    }

    fn encode(&self, value: &Value) -> Tag {
        let [min, max] = [&value.items()[0], &value.items()[1]];
        if same_point(min, max) { encode(self.point, min) } else { Tag::List(vec![encode(self.point, min), encode(self.point, max)]) }
    }
}
