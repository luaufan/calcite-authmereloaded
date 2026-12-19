use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play;

use super::attributes::Attributes;
use super::inventory::Inventory;

pub(in crate::game) const ARMOR_SLOTS: [EquipmentSlot; 5] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head, EquipmentSlot::Body];

const SWAP_HANDS_EVENT: u8 = 55;

pub trait Worn {
    fn item_by_slot(&self, slot: EquipmentSlot) -> Option<&ItemStack>;

    fn has_changed(&self, previous: Option<&ItemStack>, current: Option<&ItemStack>) -> bool {
        previous != current
    }
}

impl Worn for Inventory {
    fn item_by_slot(&self, slot: EquipmentSlot) -> Option<&ItemStack> {
        Inventory::item_by_slot(self, slot)
    }
}

#[repr(C)]
pub struct Equipment {
    filled: u16,
    last: Vec<Option<ItemStack>>,
}

pub struct Detected {
    pub packets: Vec<Vec<u8>>,
    pub changed: Vec<(EquipmentSlot, Option<ItemStack>)>,
}

impl Equipment {
    pub fn new() -> Equipment {
        Equipment {
            last: vec![None; EquipmentSlot::VALUES.len()],
            filled: 0,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.filled == 0
    }

    fn remember(&mut self, slot: EquipmentSlot, stack: Option<ItemStack>) {
        let bit = 1 << slot as u16;
        self.filled = if stack.is_some() { self.filled | bit } else { self.filled & !bit };
        self.last[slot as usize] = stack;
    }

    pub fn detect_changes(
        &mut self,
        entity_id: i32,
        inventory: &impl Worn,
        attributes: &mut Attributes,
    ) -> Detected {
        let mut changed = Vec::new();
        let mut previous_items = Vec::new();
        for slot in EquipmentSlot::VALUES {
            let previous = self.last[slot as usize].as_ref();
            if !inventory.has_changed(previous, inventory.item_by_slot(slot)) {
                continue;
            }
            changed.push(slot);
            previous_items.push((slot, previous.cloned()));
            if let Some(previous) = previous {
                for modifier in previous.modifiers(slot) {
                    attributes.remove_modifier(modifier.attribute, &modifier.id);
                }
            }
        }
        for &slot in &changed {
            if let Some(current) = inventory.item_by_slot(slot)
                && !current.is_broken()
            {
                for modifier in current.modifiers(slot) {
                    attributes.replace_modifier(
                        modifier.attribute,
                        &modifier.id,
                        modifier.amount,
                        modifier.operation,
                    );
                }
            }
        }
        let mut to_trackers = Vec::new();
        if self.swapped_hands(&changed, inventory) {
            to_trackers.push(play::entity_event(entity_id, SWAP_HANDS_EVENT));
            changed.retain(|slot| !matches!(slot, EquipmentSlot::MainHand | EquipmentSlot::OffHand));
            for slot in [EquipmentSlot::MainHand, EquipmentSlot::OffHand] {
                self.remember(slot, inventory.item_by_slot(slot).cloned());
            }
        }
        if changed.is_empty() {
            return Detected { packets: to_trackers, changed: previous_items };
        }
        let mut slots = Vec::with_capacity(changed.len());
        for slot in changed {
            let current = inventory.item_by_slot(slot);
            slots.push((ordinal(slot), encoded(current)));
            self.remember(slot, current.cloned());
        }
        to_trackers.push(play::set_equipment(entity_id, &slots));
        Detected { packets: to_trackers, changed: previous_items }
    }

    fn swapped_hands(&self, changed: &[EquipmentSlot], inventory: &impl Worn) -> bool {
        let main = EquipmentSlot::MainHand;
        let off = EquipmentSlot::OffHand;
        changed.contains(&main)
            && changed.contains(&off)
            && inventory.item_by_slot(main) == self.last[off as usize].as_ref()
            && inventory.item_by_slot(off) == self.last[main as usize].as_ref()
    }
}

pub fn pairing_packet(entity_id: i32, inventory: &impl Worn) -> Option<Vec<u8>> {
    let slots: Vec<(u8, Vec<u8>)> = EquipmentSlot::VALUES
        .into_iter()
        .filter_map(|slot| {
            let stack = inventory.item_by_slot(slot)?;
            Some((ordinal(slot), encoded(Some(stack))))
        })
        .collect();
    (!slots.is_empty()).then(|| play::set_equipment(entity_id, &slots))
}

pub fn slot_packet(slot: EquipmentSlot, stack: Option<&ItemStack>) -> (u8, Vec<u8>) {
    (ordinal(slot), encoded(stack))
}

fn ordinal(slot: EquipmentSlot) -> u8 {
    EquipmentSlot::VALUES
        .iter()
        .position(|&value| value == slot)
        .expect("every slot is in VALUES") as u8
}

fn encoded(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut item = Vec::new();
    ItemStack::write_optional(stack, &mut item);
    item
}
