use calcite_java::uuid::uuid_to_string;
use calcite_items::{Stored, Value, component_id, decode_component};
use calcite_loot::{EntityFacts, EntityState, SlotItems};
use calcite_nbt::{Compound, Tag};

use super::entity::{Behavior, Entity};

const CUSTOM_DATA: &str = "minecraft:custom_data";

pub fn entity_state(entity: &Entity, living: bool) -> EntityState {
    let fall_flying = living && super::mob::fall_flying(entity);
    EntityState {
        on_ground: entity.body.on_ground,
        crouching: super::mob::is_crouching(entity),
        sprinting: entity.data.sprinting(),
        swimming: entity.data.swimming(),
        flying: fall_flying,
        fall_flying,
        in_water: entity.wetness.in_water(),
        motion: super::minecart::known_movement(entity),
        fall_distance: entity.body.fall_distance,
        tick_count: entity.tick_count,
        support: entity.body.support(),
    }
}

pub fn custom_data_component(data: Option<&Compound>) -> (u16, Value) {
    let id = component_id(CUSTOM_DATA).expect("vanilla has custom data");
    (id, Value::Nbt(Tag::Compound(data.map_or_else(Compound::new, Compound::copy))))
}

pub fn component_value(component: &str, tag: &Tag) -> Option<(u16, Value)> {
    let id = component_id(component)?;
    decode_component(&Stored, id, tag).into_result().ok().map(|value| (id, value))
}

fn behavior_components(entity: &Entity) -> Vec<(u16, Value)> {
    match &entity.behavior {
        Behavior::Painting(_) => super::hanging::painting::implicit_components(entity),
        Behavior::Cushion(_) => super::cushion::implicit_components(entity),
        Behavior::Cloud(cloud) => super::cloud::implicit_components(cloud),
        _ => Vec::new(),
    }
}

pub fn plain_facts(entity: &Entity) -> EntityFacts {
    let reads = calcite_loot::loot_reads();
    let components = match reads.components {
        true => {
            let mut components = behavior_components(entity);
            components.push(custom_data_component(entity.custom_compound()));
            components
        }
        false => Vec::new(),
    };
    let mut facts = EntityFacts {
        kind: entity.kind as u32,
        on_fire: entity.on_fire(),
        position: entity.body.position,
        score_name: if reads.score_name { uuid_to_string(entity.uuid) } else { String::new() },
        uuid: entity.uuid,
        state: entity_state(entity, false),
        tags: if reads.tags { entity.tags.to_vec() } else { Vec::new() },
        components,
        slots: if reads.slots { super::slot_items::entity_slots(entity) } else { SlotItems::default() },
        ..EntityFacts::default()
    };
    if let Some(parts) = &entity.own_parts {
        parts.complete(&mut facts);
    }
    facts
}
