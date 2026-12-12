use calcite_data::{PaintingSize, SoundEvent, SoundVariant, SpawnCondition, SpawnSelector, VariantSpawn, Variants};

use crate::fast_items::sound_event;

use crate::load::LoadedRegistry;
use crate::value::Value;

const SPAWNING: [&str; 7] = [
    "minecraft:cat_variant",
    "minecraft:chicken_variant",
    "minecraft:cow_variant",
    "minecraft:frog_variant",
    "minecraft:pig_variant",
    "minecraft:wolf_variant",
    "minecraft:zombie_nautilus_variant",
];
const SOUNDS: [&str; 5] = [
    "minecraft:cat_sound_variant",
    "minecraft:chicken_sound_variant",
    "minecraft:cow_sound_variant",
    "minecraft:pig_sound_variant",
    "minecraft:wolf_sound_variant",
];
const PAINTINGS: &str = "minecraft:painting_variant";

fn leaked(text: &str) -> &'static str {
    text.to_owned().leak()
}

pub fn variants(registries: &[LoadedRegistry]) -> Variants {
    let mut spawns = Vec::new();
    let mut sounds = Vec::new();
    let mut paintings = Vec::new();
    for registry in registries {
        let name = registry.data.name;
        if SPAWNING.contains(&name) {
            spawns.extend(registry.entries.iter().map(|entry| spawn(registry, &entry.id, &entry.value)));
        } else if SOUNDS.contains(&name) {
            sounds.extend(registry.entries.iter().map(|entry| sound(registry, &entry.id, &entry.value)));
        } else if name == PAINTINGS {
            paintings.extend(registry.entries.iter().map(|entry| painting(&entry.id, &entry.value)));
        }
    }
    Variants { spawns, sounds, paintings }
}

fn spawn(registry: &LoadedRegistry, id: &str, value: &Value) -> VariantSpawn {
    let schema = registry.data.element;
    let index = schema.field_index("spawn_conditions").expect("spawning variants have spawn conditions");
    let selectors: Vec<SpawnSelector> = value.at(index).items().iter().map(selector).collect();
    VariantSpawn { registry: registry.data.name, key: leaked(id), selectors: selectors.leak() }
}

fn selector(value: &Value) -> SpawnSelector {
    let condition = value.field(0).map_or(SpawnCondition::Always, condition);
    SpawnSelector { priority: value.at(1).int(), condition }
}

fn condition(value: &Value) -> SpawnCondition {
    let (kind, body) = value.case();
    match kind {
        0 => SpawnCondition::Structures(holder_names(body.at(0))),
        1 => {
            let bound = |index: usize| body.at(0).field(index).map(Value::double);
            SpawnCondition::MoonBrightness(bound(0), bound(1))
        }
        _ => SpawnCondition::Biomes(holder_names(body.at(0))),
    }
}

fn holder_names(value: &Value) -> &'static [&'static str] {
    let names: Vec<&'static str> = match value {
        Value::TagSet(tag) => vec![leaked(&format!("#{tag}"))],
        other => other.items().iter().map(|item| leaked(item.text())).collect(),
    };
    names.leak()
}

fn sound_set(schema: &'static crate::schema::Schema, value: &Value) -> &'static [(&'static str, SoundEvent)] {
    let present = schema.fields().iter().enumerate().filter_map(|(index, field)| Some((field.name, value.field(index)?)));
    let sounds: Vec<(&'static str, SoundEvent)> = present.map(|(name, sound)| (name, sound_event(sound))).collect();
    sounds.leak()
}

fn sound(registry: &LoadedRegistry, id: &str, value: &Value) -> SoundVariant {
    let schema = registry.data.element;
    let (adult, baby) = match (schema.field_index("adult_sounds"), schema.field_index("baby_sounds")) {
        (Some(adult), Some(baby)) => {
            let set = schema.fields()[adult].schema;
            (sound_set(set, value.at(adult)), Some(sound_set(set, value.at(baby))))
        }
        _ => (sound_set(schema, value), None),
    };
    SoundVariant { registry: registry.data.name, key: leaked(id), adult, baby }
}

fn painting(id: &str, value: &Value) -> PaintingSize {
    PaintingSize { key: leaked(id), width: value.at(0).int(), height: value.at(1).int() }
}
