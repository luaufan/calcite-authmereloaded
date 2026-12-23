use calcite_items::ItemStack;

use super::Game;
use super::entities::minecart::{self, CartKind};
use super::entities::{Behavior, vehicle};
use crate::physics::Aabb;
use crate::world::{CartPull, LooseItems, suck_area};

const LEVEL_RISE: f64 = 0.5;
const SUCK_BOTTOM: f64 = 11.0 / 16.0;
const SUCK_TOP: f64 = 2.0;
const SUCK_HALF: f64 = 0.5;
const OWN_GROWTH: f64 = 0.25;
const SOURCE_RISE: f64 = 1.0;
const SOURCE_HALF: f64 = 0.5;

impl Game {
    pub(super) fn hopper_cart_consume(&mut self, level: usize, id: i32) {
        let Some((position, area, stops, enabled)) = self.entities[level].get_mut(id).filter(|entity| !entity.removed).and_then(|entity| {
            let (position, area) = (entity.body.position, entity.bounding_box());
            let cart = minecart::state_mut(entity).filter(|cart| cart.kind == CartKind::Hopper)?;
            Some((position, area, std::mem::take(&mut cart.step_stops), cart.enabled))
        }) else {
            return;
        };
        let at_stops = stops.into_iter().map(|stop| (stop, area.moved([0, 1, 2].map(|axis| stop[axis] - position[axis]))));
        for (stop, stop_area) in at_stops.chain(enabled.then_some((position, area))) {
            if self.hopper_cart_take(level, id, stop, &stop_area) {
                return;
            }
        }
    }

    fn hopper_cart_take(&mut self, level: usize, id: i32, [x, y, z]: [f64; 3], area: &Aabb) -> bool {
        let level_position = [x, y + LEVEL_RISE, z];
        let lent = self.lend_containers(level, self.cart_neighbours(level, id, level_position));
        let taken = self.hopper_cart_suck(level, id, level_position, area);
        self.return_container_entities(level, lent);
        taken
    }

    fn cart_neighbours(&self, level: usize, id: i32, [x, y, z]: [f64; 3]) -> Vec<i32> {
        let center = [x, y + SOURCE_RISE, z];
        let area = Aabb::new(center.map(|axis| axis - SOURCE_HALF), center.map(|axis| axis + SOURCE_HALF));
        let store = &self.entities[level];
        let mut ids = vec![id];
        ids.extend(store.search(&area).into_iter().filter(|other| *other != id && store.get(*other).and_then(vehicle::cargo).is_some()));
        ids
    }

    fn hopper_cart_suck(&mut self, level: usize, id: i32, level_position: [f64; 3], area: &Aabb) -> bool {
        let pulled = self.shared.world.levels[level].hopper_cart_pull(id, level_position);
        if pulled == CartPull::Taken {
            return true;
        }
        let [x, y, z] = level_position;
        let suck = Aabb::new([x - SUCK_HALF, y - SUCK_HALF + SUCK_BOTTOM, z - SUCK_HALF], [x + SUCK_HALF, y - SUCK_HALF + SUCK_TOP, z + SUCK_HALF]);
        if pulled == CartPull::NoContainer && self.suck_items_in(level, id, &suck) {
            return true;
        }
        self.suck_items_in(level, id, &area.inflate([OWN_GROWTH, 0.0, OWN_GROWTH]))
    }

    fn suck_items_in(&mut self, level: usize, id: i32, area: &Aabb) -> bool {
        let store = &self.entities[level];
        let items: Vec<i32> = store
            .search(area)
            .into_iter()
            .filter(|other| store.get(*other).is_some_and(|entity| !entity.removed && matches!(entity.behavior, Behavior::Item(_)) && entity.bounding_box().intersects(area)))
            .collect();
        items.into_iter().any(|item| self.take_item_entity(level, id, item))
    }

    fn take_item_entity(&mut self, level: usize, id: i32, item: i32) -> bool {
        let Some(stack) = self.entities[level].get(item).and_then(|entity| match &entity.behavior {
            Behavior::Item(state) => Some(state.stack.clone()),
            _ => None,
        }) else {
            return false;
        };
        let left = self.shared.world.levels[level].insert_into_entity_chest(id, stack.clone()).unwrap_or_else(|| stack.copy_with_count(0));
        let taken = left.is_empty();
        if let Some(entity) = self.entities[level].get_mut(item)
            && let Behavior::Item(state) = &mut entity.behavior
        {
            state.set_stack(&mut entity.data, left);
        }
        if taken {
            self.discard_entity(level, item);
        }
        taken
    }
}

impl Game {
    pub(super) fn lend_loose_items(&mut self, level: usize) {
        let mut loose = LooseItems::default();
        let store = &self.entities[level];
        let hoppers = if store.holds(super::entities::item_kind()) { self.shared.world.levels[level].hopper_positions() } else { Vec::new() };
        let holding = if hoppers.is_empty() { Default::default() } else { store.sections_holding(super::entities::item_kind()) };
        for hopper in hoppers {
            let area = suck_area(hopper);
            if !super::entities::Entities::may_hold(&area, &holding) {
                continue;
            }
            for id in store.search(&area) {
                if let Some(entity) = store.get(id).filter(|entity| !entity.removed && entity.bounding_box().intersects(&area))
                    && let Behavior::Item(item) = &entity.behavior
                {
                    loose.add(hopper, id, &item.stack);
                }
            }
        }
        self.shared.world.levels[level].lend_loose_items(loose);
    }

    pub(super) fn return_loose_items(&mut self, level: usize) {
        let touched = self.shared.world.levels[level].take_loose_items().touched();
        self.write_loose_items(level, touched);
    }

    pub(super) fn settle_loose_items(&mut self, level: usize) {
        let touched = self.shared.world.levels[level].take_touched_loose_items();
        self.write_loose_items(level, touched);
    }

    fn write_loose_items(&mut self, level: usize, touched: Vec<(i32, ItemStack)>) {
        for (id, stack) in touched {
            let emptied = stack.is_empty();
            if let Some(entity) = self.entities[level].get_mut(id)
                && let Behavior::Item(item) = &mut entity.behavior
            {
                item.set_stack(&mut entity.data, stack);
            }
            if emptied {
                self.discard_entity(level, id);
            }
        }
    }
}

impl Game {
    pub(in crate::game) fn catch_in_hopper(&mut self, level: usize, id: i32, pos: [i32; 3]) {
        let Some(stack) = self.entities[level]
            .get(id)
            .filter(|entity| entity.bounding_box().intersects(&suck_area(pos)))
            .and_then(|entity| match &entity.behavior {
                Behavior::Item(item) => Some(item.stack.clone()),
                _ => None,
            })
        else {
            return;
        };
        let lent = self.lend_container_entities(level);
        let left = self.shared.world.levels[level].hopper_catch(pos, &stack);
        self.return_container_entities(level, lent);
        self.send_level_events(level);
        let Some(left) = left else {
            return;
        };
        let emptied = left.is_empty();
        if let Some(entity) = self.entities[level].get_mut(id)
            && let Behavior::Item(item) = &mut entity.behavior
        {
            item.set_stack(&mut entity.data, left);
        }
        if emptied {
            self.discard_entity(level, id);
        }
    }
}
