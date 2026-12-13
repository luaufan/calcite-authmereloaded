use calcite_codec::DataResult;
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;

use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::hash::{entries, hash};
use crate::schema::{Custom, Schema};
use crate::value::Value;

pub struct Promoted {
    pub schema: &'static Schema,
    pub prefix: &'static str,
}

impl Custom for Promoted {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        match decode(decoding, self.schema, input) {
            DataResult::Success(value) => DataResult::Success(value),
            DataResult::Error(message, partial) => {
                let text = message.render();
                decoding.logged.borrow_mut().push(format!("{}{text}", self.prefix));
                match partial {
                    Some(value) => DataResult::Success(value),
                    None => DataResult::error(move || text),
                }
            }
        }
    }

    fn encode(&self, value: &Value) -> Tag {
        encode(self.schema, value)
    }

    fn hash(&self, value: &Value) -> u32 {
        hash(self.schema, value)
    }

    fn hash_entries(&self, value: &Value) -> Vec<(u32, u32)> {
        entries(self.schema, value)
    }
}
