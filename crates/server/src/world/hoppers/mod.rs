mod carts;
mod composter;
mod direct;
mod inventory;
mod loose;

use calcite_data::{BlockState, Direction};
use calcite_items::ItemStack;

use super::Level;
use super::block_entities::{Data, Hopper, Ticker};
use super::blocks::{Pos, UPDATE_CLIENTS};
use super::chunk_slots::Kept;
use super::interaction::{facing, is_true, with_bool};
pub use carts::CartPull;
pub use inventory::{Inventory, Kind as InventoryKind};
pub use loose::{LooseItems, suck_area};
pub(in crate::world) use inventory::Kind;
use direct::Direct;
pub(in crate::world) use direct::HopperMemo;

const ENABLED: &str = "enabled";
const MOVE_ITEM_SPEED: i32 = 8;
const BLOCK_CENTER: f64 = 0.5;

impl Level {
    pub(in crate::world) fn hopper_power_changed(&mut self, state: BlockState, pos: Pos) {
        let enabled = !self.has_neighbor_signal(pos);
        if enabled != is_true(state, ENABLED) {
            self.set_block(pos, with_bool(state, ENABLED, enabled), UPDATE_CLIENTS);
        }
    }

    pub(in crate::world) fn tick_hopper(&mut self, pos: Pos, state: BlockState) {
        let game_time = self.game_time();
        let Some(hopper) = self.hopper_mut(pos) else {
            return;
        };
        hopper.cooldown = hopper.cooldown.wrapping_sub(1);
        hopper.ticked = game_time;
        if hopper.cooldown > 0 {
            return;
        }
        hopper.cooldown = 0;
        if is_true(state, ENABLED) {
            self.move_items(pos, Inventory { first: pos, second: None, kind: Kind::Hopper }, state, Through(Level::suck_in_items));
        }
    }

    pub(in crate::world) fn tick_hopper_quickly(&mut self, id: u64, pos: Pos, kind: u16) -> bool {
        if !self.is_in_valid_bounds(pos) {
            return false;
        }
        let game_time = self.game_time();
        let key = (pos[0] >> 4, pos[2] >> 4);
        let hint = self.tickers.slot_hint(id);
        let Some(Kept { chunk, entities, .. }) = self.chunks.kept_mut(&key) else {
            return false;
        };
        let state = chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        if state.block_entity_type() != Some(kind) {
            return false;
        }
        let Some((entity, slot)) = entities.get_mut_unrevised(pos, hint) else {
            return false;
        };
        let Data::Hopper(hopper) = &mut entity.data else {
            return false;
        };
        let due = !counts_down(hopper, game_time);
        if due {
            hopper.cooldown = 0;
            hopper.ticked = game_time;
        }
        let settled = (due && hopper.container.loot.is_none()).then(|| (hopper.container.items.iter().all(Option::is_none), items_full(&hopper.container.items)));
        self.touch_chunk(key);
        self.tickers.ticked_valid(id, slot);
        if due && is_true(state, ENABLED) {
            let own = Inventory { first: pos, second: None, kind: Kind::Hopper };
            match settled {
                Some((empty, full)) => self.move_items(pos, own, state, Direct { id, slot, empty, full }),
                None => self.move_items(pos, own, state, Through(Level::suck_in_items)),
            };
        }
        true
    }

    pub fn hopper_positions(&self) -> Vec<Pos> {
        self.tickers.positions_of(Ticker::Hopper)
    }

    pub(in crate::world) fn hopper_inventory(&self, pos: Pos) -> Option<Inventory> {
        self.inventory_at(pos)
    }

    pub(in crate::world) fn container_at_block(&mut self, pos: Pos) -> Option<Inventory> {
        self.container_at(pos, pos.map(|axis| f64::from(axis) + BLOCK_CENTER))
    }

    fn hopper_mut(&mut self, pos: Pos) -> Option<&mut Hopper> {
        match &mut self.block_entity_in_chunk(pos)?.data {
            Data::Hopper(hopper) => Some(hopper),
            _ => None,
        }
    }

    fn hopper_at(&self, pos: Pos) -> Option<&Hopper> {
        match &self.block_entity(pos)?.data {
            Data::Hopper(hopper) => Some(hopper),
            _ => None,
        }
    }

    fn hopper_full(&mut self, own: Inventory) -> bool {
        if let Some(items) = self.settled_items(own) {
            return items_full(items);
        }
        (0..self.inventory_size(own)).all(|slot| {
            self.inventory_item(own, slot)
                .is_some_and(|stack| stack.count == stack.max_stack_size())
        })
    }

    fn eject_items(&mut self, mut own: Inventory, state: BlockState) -> bool {
        let Some(facing) = facing(state) else {
            return false;
        };
        let Some(mut target) = self.container_at_block(facing.relative(own.first)) else {
            return false;
        };
        let face = facing.opposite();
        if self.inventory_full(target, face) {
            return false;
        }
        let filled = self.filled_slots(own);
        for slot in 0..self.inventory_size(own) {
            if filled.is_some_and(|mask| mask & 1 << slot == 0) {
                continue;
            }
            let Some(stack) = self.inventory_item(own, slot) else {
                continue;
            };
            let one = self.take_one(&mut own, slot, &stack);
            if self.add_item(Some(own), &mut target, one, Some(face)).is_none() {
                self.inventory_changed(target);
                return true;
            }
            self.restore(own, slot, stack);
        }
        false
    }

    fn suck_in_items(&mut self, own: Inventory) -> bool {
        match self.container_at_block(Direction::Up.relative(own.first)) {
            Some(source) => self.pull_from(source, own),
            None => self.suck_loose_items(own),
        }
    }

    fn pull_from(&mut self, mut source: Inventory, mut own: Inventory) -> bool {
        let filled = self.filled_slots(source);
        if filled == Some(0) {
            return false;
        }
        for &slot in self.face_slots(source, Some(Direction::Down)) {
            if filled.is_some_and(|mask| mask & 1 << slot == 0) {
                continue;
            }
            let Some(stack) = self.inventory_item(source, slot) else {
                continue;
            };
            if !self.can_take_from(source, own, slot, &stack, Direction::Down) {
                continue;
            }
            let one = self.take_one(&mut source, slot, &stack);
            if self.add_item(Some(source), &mut own, one, None).is_none() {
                self.inventory_changed(source);
                return true;
            }
            self.restore(source, slot, stack);
        }
        false
    }

    fn take_one(&mut self, inventory: &mut Inventory, slot: usize, stack: &ItemStack) -> ItemStack {
        let rest = stack.copy_with_count(stack.count - 1);
        self.set_inventory_item(*inventory, slot, Some(rest));
        self.removed_from(*inventory, slot);
        inventory.mark_changed();
        stack.copy_with_count(1)
    }

    fn restore(&mut self, inventory: Inventory, slot: usize, stack: ItemStack) {
        if stack.count == 1 {
            self.put_inventory_item(inventory, slot, stack);
        } else {
            self.set_inventory_item(inventory, slot, Some(stack));
        }
    }

    fn inventory_full(&mut self, inventory: Inventory, face: Direction) -> bool {
        if let Some(items) = self.settled_items(inventory) {
            return items.iter().all(|slot| slot.as_ref().is_some_and(|stack| stack.count >= stack.max_stack_size()));
        }
        self.face_slots(inventory, Some(face)).iter().all(|&slot| {
            self.inventory_item(inventory, slot)
                .is_some_and(|stack| stack.count >= stack.max_stack_size())
        })
    }

    pub(in crate::world) fn add_item(&mut self, from: Option<Inventory>, into: &mut Inventory, stack: ItemStack, face: Option<Direction>) -> Option<ItemStack> {
        let mut remaining = Some(stack);
        for &slot in self.face_slots(*into, face) {
            let Some(stack) = remaining.take() else {
                break;
            };
            remaining = self.try_move_in(from, into, stack, slot);
        }
        remaining
    }

    fn try_move_in(&mut self, from: Option<Inventory>, into: &mut Inventory, mut stack: ItemStack, slot: usize) -> Option<ItemStack> {
        let target = *into;
        if !self.can_place_in(target, slot, &stack) {
            return Some(stack);
        }
        let was_empty = self.inventory_empty(target);
        let moved = match self.inventory_item(target, slot) {
            None => {
                match target.kind {
                    Kind::Composter { state, .. } => self.composter_slot_changed(state, target.first, Some(&stack), composter::thrown_title(from)),
                    _ => self.put_inventory_item(target, slot, stack.clone()),
                }
                stack.count = 0;
                true
            }
            Some(mut current) => match merge_count(&current, &stack, stack.count) {
                Some(count) => {
                    stack.count -= count;
                    current.count += count;
                    self.set_inventory_item(target, slot, Some(current));
                    count > 0
                }
                None => false,
            },
        };
        if moved {
            if was_empty && target.kind == Kind::Hopper {
                self.restart_cooldown(from, target);
            }
            self.inventory_changed(target);
            into.mark_changed();
        }
        (!stack.is_empty()).then_some(stack)
    }

    fn restart_cooldown(&mut self, from: Option<Inventory>, into: Inventory) {
        let from_ticked = from.filter(|from| from.kind == Kind::Hopper).and_then(|from| self.hopper_at(from.first)).map(|hopper| hopper.ticked);
        if let Some(hopper) = self.hopper_mut(into.first) {
            restart(hopper, from_ticked);
        }
    }
}

pub(super) trait Transfer {
    fn empty(&mut self, level: &mut Level, own: Inventory) -> bool;
    fn eject(&mut self, level: &mut Level, own: Inventory, state: BlockState) -> bool;
    fn full(&mut self, level: &mut Level, own: Inventory) -> bool;
    fn pull(&mut self, level: &mut Level, own: Inventory) -> bool;
}

pub(super) struct Through<F>(pub F);

impl<F: FnMut(&mut Level, Inventory) -> bool> Transfer for Through<F> {
    fn empty(&mut self, level: &mut Level, own: Inventory) -> bool {
        level.inventory_empty(own)
    }

    fn eject(&mut self, level: &mut Level, own: Inventory, state: BlockState) -> bool {
        level.eject_items(own, state)
    }

    fn full(&mut self, level: &mut Level, own: Inventory) -> bool {
        level.hopper_full(own)
    }

    fn pull(&mut self, level: &mut Level, own: Inventory) -> bool {
        (self.0)(level, own)
    }
}

pub(in crate::world) fn counts_down(hopper: &mut Hopper, game_time: i64) -> bool {
    let cooldown = hopper.cooldown.wrapping_sub(1);
    if cooldown <= 0 {
        return false;
    }
    hopper.cooldown = cooldown;
    hopper.ticked = game_time;
    true
}

fn items_full(items: &[Option<ItemStack>]) -> bool {
    items.iter().all(|slot| slot.as_ref().is_some_and(|stack| stack.count == stack.max_stack_size()))
}

fn merge_count(current: &ItemStack, stack: &ItemStack, count: i32) -> Option<i32> {
    (current.count <= current.max_stack_size() && current.same_item_same_components(stack)).then(|| count.min(stack.max_stack_size() - current.count))
}

fn restart(into: &mut Hopper, from_ticked: Option<i64>) {
    if into.cooldown > MOVE_ITEM_SPEED {
        return;
    }
    let skip = i32::from(from_ticked.is_some_and(|ticked| into.ticked >= ticked));
    into.cooldown = MOVE_ITEM_SPEED - skip;
}
