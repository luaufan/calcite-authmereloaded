use calcite_codec::DataResult;
use calcite_data::environment_attribute;
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;

use super::attributes::{ATTRIBUTES, NETWORK_ATTRIBUTES};
use super::carvers::CARVER_DIRECT;
use super::colors::STRING_RGB_COLOR;
use super::features::PLACED_STEP;
use super::promoted::Promoted;
use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::schema::{Custom, FLOAT, HolderSetShape, Preset, Schema, defaulted, inline, list, optional, required};
use crate::value::Value;

pub struct Positional;

impl Custom for Positional {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        decode(decoding, &ATTRIBUTES, input).flat_map(|attributes| {
            let Value::Map(entries) = &attributes else {
                return DataResult::Success(attributes);
            };
            let illegal: Vec<String> = entries
                .iter()
                .map(|(name, _)| name.text())
                .filter(|name| environment_attribute(name).is_some_and(|data| !data.positional))
                .map(str::to_owned)
                .collect();
            if illegal.is_empty() {
                return DataResult::Success(attributes);
            }
            DataResult::error(move || format!("The following attributes cannot be positional: [{}]", illegal.join(", ")))
        })
    }

    fn encode(&self, value: &Value) -> Tag {
        encode(&ATTRIBUTES, value)
    }
}

const TEMPERATURE_MODIFIERS: Schema = Schema::Enum(&["none", "frozen"]);
const GRASS_COLOR_MODIFIERS: Schema = Schema::Enum(&["none", "dark_forest", "swamp"]);
const CLIMATE: Schema = Schema::Record(&[
    required("has_precipitation", &Schema::Bool),
    required("temperature", &FLOAT),
    defaulted("temperature_modifier", &TEMPERATURE_MODIFIERS, Preset::Str("none")),
    required("downfall", &FLOAT),
]);
const EFFECTS: Schema = Schema::Record(&[
    required("water_color", &STRING_RGB_COLOR),
    optional("foliage_color", &STRING_RGB_COLOR),
    optional("dry_foliage_color", &STRING_RGB_COLOR),
    optional("grass_color", &STRING_RGB_COLOR),
    defaulted("grass_color_modifier", &GRASS_COLOR_MODIFIERS, Preset::Str("none")),
]);
const CARVERS: Schema = Schema::Holders(HolderSetShape {
    registry: "minecraft:worldgen/carver",
    inline: &CARVER_DIRECT,
    always_list: false,
});
static FEATURES: Schema = list(&PLACED_STEP);
static PROMOTED_CARVERS: Schema = Schema::Custom(&Promoted { schema: &CARVERS, prefix: "Carver: " });
static PROMOTED_FEATURES: Schema = Schema::Custom(&Promoted { schema: &FEATURES, prefix: "Features: " });
static GENERATION: Schema = Schema::Record(&[required("carvers", &PROMOTED_CARVERS), required("features", &PROMOTED_FEATURES)]);
const EMPTY_MAP: Preset = Preset::Built(|| Value::Map(Vec::new()));

pub static BIOME: Schema = Schema::Record(&[
    inline(&CLIMATE),
    defaulted("attributes", &Schema::Custom(&Positional), EMPTY_MAP),
    required("effects", &EFFECTS),
    inline(&GENERATION),
]);

pub const BIOME_NETWORK: Schema = Schema::Record(&[inline(&CLIMATE), defaulted("attributes", &NETWORK_ATTRIBUTES, EMPTY_MAP), required("effects", &EFFECTS)]);
