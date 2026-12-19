use calcite_data::attribute_ids::{
    BLOCK_INTERACTION_RANGE, ENTITY_INTERACTION_RANGE, MOVEMENT_SPEED, SCALE,
    WAYPOINT_TRANSMIT_RANGE,
};
use calcite_data::{attribute_supplier, attributes, entity_type_id};
use calcite_protocol::play::{self, AttributeModifier, AttributeSnapshot};
use calcite_world::{SavedAttribute, SavedModifier};

use super::attribute_instance::{Instance, Instances, Modifier};
use crate::config::Play;

const ADD_VALUE: u8 = 0;
const ADD_MULTIPLIED_TOTAL: u8 = 2;
const CREATIVE_BLOCK_RANGE: &str = "minecraft:creative_mode_block_range";
const CREATIVE_ENTITY_RANGE: &str = "minecraft:creative_mode_entity_range";
const SPRINTING: &str = "minecraft:sprinting";
const WAYPOINT_CROUCH: &str = "minecraft:waypoint_transmit_range_crouch";

const PLAYER: &str = "minecraft:player";

pub struct Attributes {
    instances: Instances,
    bases: &'static [Option<f64>],
    may_sync: u64,
    may_update: u64,
}

impl Attributes {
    pub fn load(saved: &[SavedAttribute]) -> Attributes {
        let player = entity_type_id(PLAYER).expect("the player is an entity type");
        Attributes::of_kind(player, saved)
    }

    pub fn of_kind(kind: usize, saved: &[SavedAttribute]) -> Attributes {
        assert!(attributes().len() <= u64::BITS as usize, "an attribute's change bit fits in a u64");
        let mut loaded = Attributes {
            instances: Instances::new(attributes().len()),
            bases: attribute_supplier(kind),
            may_sync: 0,
            may_update: 0,
        };
        loaded.overlay(saved);
        loaded
    }

    pub fn overlay(&mut self, saved: &[SavedAttribute]) {
        for entry in saved {
            let Some(instance) = self.instance(entry.attribute) else {
                continue;
            };
            instance.base = entry.base;
            for modifier in &entry.modifiers {
                instance.put(Modifier {
                    id: modifier.id.clone(),
                    amount: modifier.amount,
                    operation: modifier.operation,
                    permanent: true,
                });
            }
            instance.dirty();
        }
    }

    pub fn respawned(&self, keep_permanent: bool) -> Attributes {
        let mut fresh = Attributes {
            instances: Instances::new(attributes().len()),
            bases: self.bases,
            may_sync: 0,
            may_update: 0,
        };
        for (id, old) in self.instances.present() {
            fresh.set_base(id, old.base);
        }
        if keep_permanent {
            for (id, old) in self.instances.present() {
                let permanent = old.modifiers.iter().filter(|modifier| modifier.permanent);
                for modifier in permanent {
                    fresh.add_permanent_modifier(id, &modifier.id, modifier.amount, modifier.operation);
                }
            }
        }
        fresh
    }

    fn supplied(&self, id: usize) -> Option<f64> {
        self.bases.get(id).copied().flatten()
    }

    fn instance(&mut self, id: usize) -> Option<&mut Instance> {
        let definition = &attributes()[id];
        let base = self.supplied(id)?;
        self.watch(id);
        Some(self.instances.get_or_insert_with(id, || Instance::new(base, definition.syncable)))
    }

    #[inline]
    pub fn value(&self, id: usize) -> f64 {
        let definition = &attributes()[id];
        match self.instances.get(id) {
            Some(instance) => instance.value(definition),
            None => definition.sanitize(
                self.supplied(id)
                    .expect("vanilla only reads attributes the entity has"),
            ),
        }
    }

    pub fn set_base(&mut self, id: usize, base: f64) {
        if let Some(instance) = self.instance(id)
            && instance.base != base
        {
            instance.base = base;
            instance.dirty();
        }
    }

    pub fn has_attribute(&self, id: usize) -> bool {
        self.instances.get(id).is_some() || self.supplied(id).is_some()
    }

    pub fn ensure(&mut self, id: usize) -> bool {
        self.instance(id).is_some()
    }

    pub fn base(&self, id: usize) -> f64 {
        match self.instances.get(id) {
            Some(instance) => instance.base,
            None => self
                .supplied(id)
                .expect("vanilla only reads the base of attributes the entity has"),
        }
    }

    pub fn reset_base(&mut self, id: usize) -> bool {
        let Some(base) = self.supplied(id) else {
            return false;
        };
        if let Some(instance) = self.instances.get_mut(id)
            && instance.base != base
        {
            instance.base = base;
            instance.dirty();
            self.watch(id);
        }
        true
    }

    pub fn modifier(&self, attribute: usize, id: &str) -> Option<f64> {
        let instance = self.instances.get(attribute)?;
        instance.modifiers.iter().find(|modifier| modifier.id == id).map(|modifier| modifier.amount)
    }

    pub fn modifier_ids(&self, attribute: usize) -> Vec<&str> {
        self.instances
            .get(attribute)
            .into_iter()
            .flat_map(|instance| instance.modifiers.iter().map(|modifier| modifier.id.as_str()))
            .collect()
    }

    pub fn add_permanent_modifier(&mut self, attribute: usize, id: &str, amount: f64, operation: u8) {
        if let Some(instance) = self.instance(attribute) {
            instance.put(Modifier {
                id: id.to_owned(),
                amount,
                operation,
                permanent: true,
            });
            instance.dirty();
        }
    }

    pub fn saved(&self) -> Vec<SavedAttribute> {
        self.instances
            .present()
            .map(|(attribute, instance)| {
                SavedAttribute {
                    attribute,
                    base: instance.base,
                    modifiers: instance
                        .modifiers
                        .iter()
                        .filter(|modifier| modifier.permanent)
                        .map(|modifier| SavedModifier {
                            id: modifier.id.clone(),
                            amount: modifier.amount,
                            operation: modifier.operation,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    pub fn update_waypoint_range(&mut self, crouching: bool, bonus: f64) {
        if let Some(instance) = self.instance(WAYPOINT_TRANSMIT_RANGE) {
            if crouching {
                instance.add_or_update(WAYPOINT_CROUCH, bonus, ADD_MULTIPLIED_TOTAL);
            } else {
                instance.remove(WAYPOINT_CROUCH);
            }
        }
    }

    pub fn update_interaction_ranges(&mut self, creative: bool, play: &Play) {
        let bonuses = [
            (
                BLOCK_INTERACTION_RANGE,
                CREATIVE_BLOCK_RANGE,
                play.creative_block_range_bonus,
            ),
            (
                ENTITY_INTERACTION_RANGE,
                CREATIVE_ENTITY_RANGE,
                play.creative_entity_range_bonus,
            ),
        ];
        for (attribute, modifier, amount) in bonuses {
            if let Some(instance) = self.instance(attribute) {
                if creative {
                    instance.add_or_update(modifier, amount, ADD_VALUE);
                } else {
                    instance.remove(modifier);
                }
            }
        }
    }

    pub fn add_or_update_transient_modifier(&mut self, attribute: usize, id: &str, amount: f64, operation: u8) {
        if let Some(instance) = self.instance(attribute) {
            instance.add_or_update(id, amount, operation);
        }
    }

    pub fn remove_modifier(&mut self, attribute: usize, id: &str) -> bool {
        self.instance(attribute).is_some_and(|instance| instance.remove(id))
    }

    pub fn replace_modifier(&mut self, attribute: usize, id: &str, amount: f64, operation: u8) {
        if let Some(instance) = self.instance(attribute) {
            instance.remove(id);
            instance.put(Modifier {
                id: id.to_owned(),
                amount,
                operation,
                permanent: false,
            });
            instance.dirty();
        }
    }

    pub fn set_sprinting(&mut self, sprinting: bool, bonus: f32) {
        self.remove_modifier(MOVEMENT_SPEED, SPRINTING);
        if sprinting {
            self.replace_modifier(
                MOVEMENT_SPEED,
                SPRINTING,
                f64::from(bonus),
                ADD_MULTIPLIED_TOTAL,
            );
        }
    }

    pub fn scale(&self) -> f32 {
        self.value(SCALE) as f32
    }

    pub fn read_movement_speed(&mut self) {
        self.instance(MOVEMENT_SPEED);
    }

    fn watch(&mut self, id: usize) {
        self.may_sync |= 1 << id;
        self.may_update |= 1 << id;
    }

    pub fn take_dirty(&mut self, entity_id: i32) -> Option<Vec<u8>> {
        let watched = std::mem::take(&mut self.may_sync);
        if watched == 0 {
            return None;
        }
        let mut changed_ids = Vec::new();
        for id in (0..self.instances.len()).filter(|id| watched >> id & 1 != 0) {
            if let Some(instance) = self.instances.get_mut(id)
                && instance.to_sync
            {
                instance.to_sync = false;
                changed_ids.push(id);
            }
        }
        let changed: Vec<(usize, &Instance)> = changed_ids.into_iter().filter_map(|id| Some((id, self.instances.get(id)?))).collect();
        snapshot(entity_id, &changed)
    }

    pub fn syncable(&self, entity_id: i32) -> Option<Vec<u8>> {
        let syncable: Vec<(usize, &Instance)> = self
            .instances
            .present()
            .filter(|(_, instance)| instance.syncable)
            .collect();
        snapshot(entity_id, &syncable)
    }

    pub fn take_updated(&mut self) -> Vec<usize> {
        let watched = std::mem::take(&mut self.may_update);
        let mut updated = Vec::new();
        if watched == 0 {
            return updated;
        }
        for id in (0..self.instances.len()).filter(|id| watched >> id & 1 != 0) {
            if let Some(instance) = self.instances.get_mut(id)
                && instance.to_update
            {
                instance.to_update = false;
                updated.push(id);
            }
        }
        updated
    }
}

fn snapshot(entity_id: i32, changed: &[(usize, &Instance)]) -> Option<Vec<u8>> {
    if changed.is_empty() {
        return None;
    }
    let modifiers: Vec<Vec<AttributeModifier>> = changed
        .iter()
        .map(|(_, instance)| {
            instance
                .modifiers
                .iter()
                .map(|modifier| AttributeModifier {
                    id: &modifier.id,
                    amount: modifier.amount,
                    operation: i32::from(modifier.operation),
                })
                .collect()
        })
        .collect();
    let snapshots: Vec<AttributeSnapshot> = changed
        .iter()
        .zip(&modifiers)
        .map(|(&(id, instance), modifiers)| AttributeSnapshot {
            attribute: id as i32,
            base: instance.base,
            modifiers,
        })
        .collect();
    Some(play::update_attributes(entity_id, &snapshots).expect("modifier ids are short"))
}
