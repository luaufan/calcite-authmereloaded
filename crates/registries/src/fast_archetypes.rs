use calcite_data::{ArchetypeExplosion, ArchetypeModifier, ArchetypeSounds, ContactDamage, HolderSet, LocationEffect, SulfurCubeArchetype, attribute_id, entry_id};

use crate::codecs::enchantment::PLACED_LOCATIONS;
use crate::codecs::float_providers::sampled;
use crate::encode::encode;
use crate::fast_items::sound_event;
use crate::fast_enchantments::json::{Json, list};
use crate::fast_enchantments::locations::{effect_of, located_among};
use crate::inline;
use crate::load::LoadedRegistry;
use crate::value::Value;

const ITEMS: &str = "minecraft:item";
const DAMAGE_TYPES: &str = "minecraft:damage_type";
const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

const LOCATION_EFFECTS: usize = 7;

pub fn archetypes(registry: &LoadedRegistry) -> Vec<SulfurCubeArchetype> {
    let files: Vec<Json> = registry.entries.iter().map(|entry| inline::json(&encode(&PLACED_LOCATIONS, entry.value.at(LOCATION_EFFECTS)))).collect();
    let effects: Vec<&Json> = files.iter().flat_map(|file| list(file).iter().map(effect_of)).collect();
    registry.entries.iter().zip(&files).map(|(entry, file)| archetype(&entry.value, located_among(list(file), &effects))).collect()
}

fn archetype(value: &Value, location_effects: &'static [LocationEffect]) -> SulfurCubeArchetype {
    let modifiers: Vec<ArchetypeModifier> = value.at(1).items().iter().filter_map(modifier).collect();
    let knockback = value.at(5);
    SulfurCubeArchetype {
        items: items(value.at(0)),
        modifiers: modifiers.leak(),
        buoyant: value.at(2).boolean(),
        explosion: value.field(3).map(|explosion| ArchetypeExplosion { power: explosion.at(0).int(), causes_fire: explosion.at(1).boolean(), fuse: explosion.at(2).int() }),
        contact_damage: value.field(4).and_then(contact_damage),
        knockback: [knockback.at(0).float(), knockback.at(1).float()],
        sounds: sounds(value.at(6)),
        location_effects,
    }
}

fn items(value: &Value) -> HolderSet {
    match value {
        Value::TagSet(tag) => HolderSet::Tag(tag.clone().leak()),
        other => {
            let ids: Vec<u32> = other.items().iter().filter_map(|item| entry_id(ITEMS, item.text())).collect();
            HolderSet::Direct(ids.leak())
        }
    }
}

fn modifier(value: &Value) -> Option<ArchetypeModifier> {
    let attribute = attribute_id(value.at(0).text())?;
    let modifier = value.at(1);
    let operation = OPERATIONS.iter().position(|name| *name == modifier.at(2).text())? as u8;
    Some(ArchetypeModifier { attribute, id: modifier.at(0).text().to_owned().leak(), amount: modifier.at(1).double(), operation })
}

fn contact_damage(value: &Value) -> Option<ContactDamage> {
    let damage_type = entry_id(DAMAGE_TYPES, value.at(0).text())?;
    Some(ContactDamage { damage_type, amount: sampled(value.at(1)), attribute_to_source: value.at(2).boolean() })
}

fn sounds(value: &Value) -> ArchetypeSounds {
    ArchetypeSounds { hit: value.field(0).map(sound_event), push: value.field(1).map(sound_event), push_threshold: value.at(2).float(), push_cooldown: value.at(3).float() }
}
