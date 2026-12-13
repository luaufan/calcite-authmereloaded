use calcite_nbt::Tag;
use calcite_registries::codecs::features::PLACED_FEATURE_DIRECT;
use calcite_registries::codecs::pools::{CORNER_CONSTRAINT, POOL_ELEMENT};
use calcite_registries::codecs::processors::PROCESSOR_LIST_DIRECT;
use calcite_registries::{decode_installed_partial, encode};
use calcite_registries::schema::Schema;
use calcite_registries::value::Value;

use super::Structures;
use crate::names::{NameId, intern};
use crate::structure_defs::{AliasDef, CornerConstraint, Corners, DensityPredicate, ElementDef, PoolDef, PoolId, Projection};
use crate::tables::density::Density;
use crate::tables::features::{Features, inline_converted};
use crate::tables::leak;
use crate::template::template_id;

fn projection(value: &Value) -> Projection {
    match value.text() {
        "rigid" => Projection::Rigid,
        _ => Projection::TerrainMatching,
    }
}

fn holder_tag(value: &Value, schema: &'static Schema) -> &'static Tag {
    leak::value(match value {
        Value::Inline(direct) => encode(schema, direct),
        named => Tag::String(named.text().to_owned()),
    })
}

pub(super) fn waterlogging(value: &Value) -> bool {
    value.text() == "apply_waterlogging"
}

impl Structures<'_, '_, '_> {
    pub(super) fn named_pool(&mut self, id: &str, value: &Value) -> PoolId {
        let name = intern(id);
        let pool = self.pool_body(value);
        self.pools.push(pool);
        self.pool_index.insert(name, self.pools.len() - 1);
        name
    }

    pub(super) fn pool(&mut self, value: &Value) -> PoolId {
        match value {
            Value::Inline(direct) => {
                let name = format!(" inline pool {}", self.pools.len());
                self.named_pool(&name, direct)
            }
            named => intern(named.text()),
        }
    }

    fn pool_body(&mut self, value: &Value) -> PoolDef {
        let fallback = self.pool(value.at(0));
        let mut elements = Vec::new();
        let mut templates = Vec::new();
        for (index, entry) in value.at(1).items().iter().enumerate() {
            elements.push(element(self.features, Some(&mut *self.density), entry.at(0)));
            templates.extend(std::iter::repeat_n(index as u16, entry.at(1).int() as usize));
        }
        PoolDef { fallback, elements: leak::slice(elements), templates: leak::slice(templates) }
    }

    pub(super) fn aliases(&self, value: &Value) -> &'static [AliasDef] {
        leak::slice(value.items().iter().map(alias).collect())
    }
}

pub fn element(features: &mut Features, density: Option<&mut Density>, value: &Value) -> ElementDef {
    projected_element(features, density, value, None)
}

fn corners(value: &Value) -> Corners {
    match value.text() {
        "top" => Corners::Top,
        "bottom" => Corners::Bottom,
        _ => Corners::All,
    }
}

fn density_predicate(density: &mut Density, value: &Value) -> DensityPredicate {
    let acceptable = value.at(1).items();
    let required = value.at(4).items();
    DensityPredicate {
        function: density.function(value.at(0)),
        acceptable: [acceptable[0].double(), acceptable[1].double()],
        padding: value.at(2).int(),
        corners: corners(value.at(3)),
        required: [required[0].int(), required[1].int()],
    }
}

fn corner_constraint(value: Option<&Value>, density: Option<&mut Density>) -> Option<&'static CornerConstraint> {
    let value = value?;
    let predicates = density.map(|density| leak::slice(value.items().iter().map(|predicate| density_predicate(density, predicate)).collect()) as &'static [DensityPredicate]);
    Some(leak::value(CornerConstraint { tag: leak::value(encode(&CORNER_CONSTRAINT, value)), predicates }))
}

fn projected_element(features: &mut Features, mut density: Option<&mut Density>, value: &Value, forced: Option<Projection>) -> ElementDef {
    let (kind, body) = value.case();
    let projected = |own: &Value| forced.unwrap_or_else(|| projection(own));
    match kind {
        0 => ElementDef::Empty,
        1 => ElementDef::Feature {
            feature: features.placed(body.at(0)),
            feature_tag: holder_tag(body.at(0), &PLACED_FEATURE_DIRECT),
            projection: projected(body.at(1)),
            corner_constraint: corner_constraint(body.field(2), density),
        },
        3 => {
            let projection = projected(body.at(1));
            let elements = body.at(0).items().iter().map(|inner| projected_element(features, density.as_deref_mut(), inner, Some(projection))).collect();
            ElementDef::List { elements: leak::slice(elements), projection, corner_constraint: corner_constraint(body.field(2), density) }
        }
        _ => ElementDef::Single {
            template: template_id(body.at(0).text()),
            legacy: kind == 2,
            processors: features.processor_list(body.at(1)),
            processors_tag: holder_tag(body.at(1), &PROCESSOR_LIST_DIRECT),
            projection: projected(body.at(2)),
            override_waterlogging: body.field(3).map(waterlogging),
            corner_constraint: corner_constraint(body.field(4), density),
        },
    }
}

pub fn saved_element(tag: &Tag) -> (Option<&'static ElementDef>, Option<String>) {
    let (value, error) = decode_installed_partial(&POOL_ELEMENT, tag);
    (value.and_then(|value| inline_converted(|features| element(features, None, &value))).map(leak::value), error)
}

fn pool_key(value: &Value) -> NameId {
    intern(value.text())
}

fn alias(value: &Value) -> AliasDef {
    let (kind, body) = value.case();
    match kind {
        0 => AliasDef::Direct { alias: pool_key(body.at(0)), target: pool_key(body.at(1)) },
        1 => AliasDef::Random {
            alias: pool_key(body.at(0)),
            targets: leak::slice(body.at(1).items().iter().map(|entry| (pool_key(entry.at(0)), entry.at(1).int())).collect()),
        },
        _ => AliasDef::RandomGroup {
            groups: leak::slice(
                body.at(0).items().iter().map(|entry| (leak::slice(entry.at(0).items().iter().map(alias).collect()) as &'static [AliasDef], entry.at(1).int())).collect(),
            ),
        },
    }
}
