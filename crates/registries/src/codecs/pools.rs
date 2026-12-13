use super::checked::{Checked, Validated};
use super::density_function::DENSITY_FUNCTION_REGISTRY;
use super::features::PLACED_FEATURE;
use super::processors::PROCESSOR_LIST;
use super::ranges::Interval;
use crate::schema::{
    DOUBLE, Dispatch, Field, Kinds, ListShape, NON_NEGATIVE_INT, Preset, Schema, case, codec_int_range, defaulted, fixed_reference, holder, list, optional,
    required,
};
use crate::value::Value;

pub const TEMPLATE_POOL_REGISTRY: &str = "minecraft:worldgen/template_pool";
pub const PROJECTION: Schema = Schema::Enum(&["terrain_matching", "rigid"]);
pub const LIQUID_SETTINGS: Schema = Schema::Enum(&["ignore_waterlogging", "apply_waterlogging"]);
pub const CORNERS: Schema = Schema::Enum(&["top", "bottom", "all"]);
const ALL_CORNERS: &str = "all";
const MAX_PARTIAL_CORNERS: i32 = 4;

static DENSITY_PREDICATE_FIELDS: [Field; 5] = [
    required("density_function", &fixed_reference(DENSITY_FUNCTION_REGISTRY)),
    required("acceptable_density", &Schema::Custom(&Interval { point: &DOUBLE })),
    defaulted("padding", &codec_int_range(0, 8), Preset::Int(0)),
    defaulted("corners", &CORNERS, Preset::Str(ALL_CORNERS)),
    required("required_corners", &Schema::Custom(&Interval { point: &codec_int_range(1, 8) })),
];
static DENSITY_PREDICATE: Schema = Schema::Custom(&Checked { fields: &DENSITY_PREDICATE_FIELDS, check: partial_corner_count });
pub static CORNER_CONSTRAINT: Schema = Schema::List(ListShape { element: &DENSITY_PREDICATE, min: 1, max: 10 });

fn partial_corner_count(value: &Value) -> Option<String> {
    let corners = value.at(3).text();
    (corners != ALL_CORNERS && value.at(4).items()[1].int() > MAX_PARTIAL_CORNERS)
        .then(|| format!("The number of required corners must be at most 4 when corners is {}", corners.to_uppercase()))
}

pub static TEMPLATE_POOL: Schema = holder(TEMPLATE_POOL_REGISTRY, &TEMPLATE_POOL_DIRECT);
pub static TEMPLATE_POOL_DIRECT: Schema = Schema::Record(&[required("fallback", &TEMPLATE_POOL), required("elements", &list(&POOL_ENTRY))]);

static POOL_ENTRY: Schema = Schema::Record(&[required("element", &POOL_ELEMENT), required("weight", &codec_int_range(1, 150))]);

static SINGLE: Schema = Schema::Record(&[
    required("location", &Schema::Identifier),
    required("processors", &PROCESSOR_LIST),
    required("projection", &PROJECTION),
    optional("override_liquid_settings", &LIQUID_SETTINGS),
    optional("corner_constraint", &CORNER_CONSTRAINT),
]);

pub static POOL_ELEMENT: Schema = Schema::Dispatch(Dispatch {
    key: "element_type",
    kinds: Kinds::Registry("minecraft:worldgen/structure_pool_element"),
    cases: &[
        case("minecraft:empty_pool_element", &Schema::Unit),
        case(
            "minecraft:feature_pool_element",
            &Schema::Record(&[required("feature", &PLACED_FEATURE), required("projection", &PROJECTION), optional("corner_constraint", &CORNER_CONSTRAINT)]),
        ),
        case("minecraft:legacy_single_pool_element", &SINGLE),
        case(
            "minecraft:list_pool_element",
            &Schema::Record(&[required("elements", &list(&POOL_ELEMENT)), required("projection", &PROJECTION), optional("corner_constraint", &CORNER_CONSTRAINT)]),
        ),
        case("minecraft:single_pool_element", &SINGLE),
    ],
});

fn non_empty_weighted(value: &Value) -> Option<String> {
    let total: i64 = value.items().iter().map(|entry| i64::from(entry.at(1).int())).sum();
    (total == 0).then(|| "Weighted list must contain at least one entry with non-zero weight".to_owned())
}

static WEIGHTED_POOL: Schema = Schema::Record(&[required("data", &Schema::Identifier), required("weight", &NON_NEGATIVE_INT)]);
static WEIGHTED_GROUP: Schema = Schema::Record(&[required("data", &list(&POOL_ALIAS)), required("weight", &NON_NEGATIVE_INT)]);
static POOL_TARGETS: Schema = Schema::Custom(&Validated { inner: &list(&WEIGHTED_POOL), check: non_empty_weighted });
static ALIAS_GROUPS: Schema = Schema::Custom(&Validated { inner: &list(&WEIGHTED_GROUP), check: non_empty_weighted });

pub static POOL_ALIAS: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/pool_alias_binding"),
    cases: &[
        case("minecraft:direct", &Schema::Record(&[required("alias", &Schema::Identifier), required("target", &Schema::Identifier)])),
        case("minecraft:random", &Schema::Record(&[required("alias", &Schema::Identifier), required("targets", &POOL_TARGETS)])),
        case("minecraft:random_group", &Schema::Record(&[required("groups", &ALIAS_GROUPS)])),
    ],
});
