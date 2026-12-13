use std::collections::{HashMap, HashSet};

use super::int_providers::bounds;
use super::placements::PLACEMENT_MODIFIER;
use crate::load::{LoadError, LoadedRegistry, Validation};
use crate::value::Value;

const PLACED_FEATURES: &str = "minecraft:worldgen/placed_feature";
const STATE_EXCEPTION: &str = "java.lang.IllegalStateException";
const UNREGISTERED: &str = "[unregistered]";
const ALLOWED: Domain = Domain { min: -16, max: 31 };
const CHUNK_SPAN: i32 = 16;
const GENERATION: usize = 3;
const FEATURES: usize = 1;
const PLACEMENT: usize = 1;

#[derive(Clone, Copy)]
struct Domain {
    min: i32,
    max: i32,
}

impl Domain {
    fn contains(self, other: Domain) -> bool {
        other.min >= self.min && other.max <= self.max
    }
}

impl std::fmt::Display for Domain {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "[{}, {}]", self.min, self.max)
    }
}

struct Member<'a> {
    name: &'a str,
    id: Option<&'a str>,
    placed: &'a Value,
}

pub fn validate_biomes(registry: &LoadedRegistry, validation: &Validation) -> Vec<LoadError> {
    let placed: HashMap<&str, &Value> = validation
        .registry(PLACED_FEATURES)
        .map(|features| features.entries.iter().map(|entry| (entry.id.as_str(), &entry.value)).collect())
        .unwrap_or_default();
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    let mut visited: HashSet<&str> = HashSet::new();
    let mut errors = Vec::new();
    for entry in &registry.entries {
        let mut problems = Vec::new();
        for (step_index, step) in entry.value.at(GENERATION).at(FEATURES).items().iter().enumerate() {
            let members = members(step, &placed, &mut tags, validation);
            for (feature_index, member) in members.iter().enumerate() {
                if member.id.is_some_and(|id| !visited.insert(id)) {
                    continue;
                }
                let domain = placement_domain(member.placed.at(PLACEMENT));
                if !ALLOWED.contains(domain) {
                    problems.push(format!("{} (features[{step_index}][{feature_index}]) has {domain}", member.name));
                }
            }
        }
        if !problems.is_empty() {
            let message = format!("{STATE_EXCEPTION}: Placement(s) cover too large domain in XZ plane, must be at most {ALLOWED}: {}", problems.join(", "));
            errors.push(LoadError { registry: registry.data.name.to_owned(), element: entry.id.clone(), exception: vec![message] });
        }
    }
    errors
}

fn members<'a>(step: &'a Value, placed: &HashMap<&'a str, &'a Value>, tags: &mut HashMap<String, Vec<String>>, validation: &Validation) -> Vec<Member<'a>> {
    let named = |id: &str| placed.get_key_value(id).map(|(id, value)| Member { name: id, id: Some(id), placed: value });
    match step {
        Value::TagSet(tag) => {
            let ids = tags.entry(tag.clone()).or_insert_with(|| validation.source.tag_values(PLACED_FEATURES, tag));
            ids.iter().filter_map(|id| named(id)).collect()
        }
        other => other
            .items()
            .iter()
            .filter_map(|holder| match holder {
                Value::Reference(id) => named(id),
                Value::Inline(value) => Some(Member { name: UNREGISTERED, id: None, placed: value }),
                _ => None,
            })
            .collect(),
    }
}

fn placement_domain(placement: &Value) -> Domain {
    placement.items().iter().fold(Domain { min: 0, max: 0 }, modify)
}

fn modify(input: Domain, modifier: &Value) -> Domain {
    let (index, body) = modifier.case();
    match PLACEMENT_MODIFIER.case_name(index) {
        "minecraft:in_square" | "minecraft:count_on_every_layer" => Domain { min: input.min, max: input.max.wrapping_add(CHUNK_SPAN - 1) },
        "minecraft:cuboid" => Domain { min: input.min, max: input.max.wrapping_add(bounds(body.at(0)).1).wrapping_sub(1) },
        "minecraft:offset" => {
            let (x, z) = (bounds(body.at(0)), bounds(body.at(2)));
            Domain { min: input.min.wrapping_add(x.0.min(z.0)), max: input.max.wrapping_add(x.1.max(z.1)) }
        }
        "minecraft:randomly_selected" => body.at(0).items().iter().map(|child| modify(input, child)).fold(Domain { min: i32::MAX, max: i32::MIN }, |found, child| Domain {
            min: found.min.min(child.min),
            max: found.max.max(child.max),
        }),
        "minecraft:fixed_placement" => {
            let section = |block: i32| (block >> 4) << 4;
            let (min_section, max_section) = (section(input.min), section(input.max));
            body.at(0).items().iter().fold(Domain { min: i32::MAX, max: i32::MIN }, |found, position| {
                let axes = position.items();
                let (x, z) = (axes[0].int() & (CHUNK_SPAN - 1), axes[2].int() & (CHUNK_SPAN - 1));
                Domain { min: min_section.wrapping_add(x.min(z)).min(found.min), max: max_section.wrapping_add(x.max(z)).max(found.max) }
            })
        }
        _ => input,
    }
}
