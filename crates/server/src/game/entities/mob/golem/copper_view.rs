use calcite_ai::brain::behaviors::{Interaction, TransportTarget, TransportView};
use calcite_ai::brain::mobs::copper_golem::{self, CopperGolemView, GolemSound, GolemState};
use calcite_data::{BlockState, UseRule};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_physics::{CollisionContext, collision_shape};

use super::super::equipment::GUARANTEED_DROP_CHANCE;
use super::super::view::MobCtx;
use super::super::fauna::sitting_cat;
use super::copper::{CopperAct, connected_chest, container_user, opened_positions, state_value};
use super::view::GolemCtx;
use crate::game::entities::tick::Effect;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::block_entities::lock::is_locked;
use crate::world::block_entities::type_name;
use crate::world::blocks::{Pos, blocked_by_block, cat_seat, chest_halves};
use crate::world::containers::Opening;
use crate::world::interaction::has_tag;

const SOURCE_TAG: &str = "minecraft:copper_chests";
const CHEST: &str = "minecraft:chest";
const TRAPPED_CHEST: &str = "minecraft:trapped_chest";
const ITEM_GET: &str = "minecraft:entity.copper_golem.no_item_get";
const ITEM_NO_GET: &str = "minecraft:entity.copper_golem.no_item_no_get";
const ITEM_DROP: &str = "minecraft:entity.copper_golem.item_drop";
const ITEM_NO_DROP: &str = "minecraft:entity.copper_golem.item_no_drop";
const SIDES: [[f64; 3]; 6] = [[0.0, -0.5, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, -0.5], [0.0, 0.0, 0.5], [-0.5, 0.0, 0.0], [0.5, 0.0, 0.0]];

type SlotWrite = (Pos, usize, Option<ItemStack>);

fn container_slots<'a>(level: &'a Level, container: &'a [Pos]) -> impl Iterator<Item = (Pos, usize, Option<ItemStack>)> + 'a {
    container.iter().flat_map(move |&pos| {
        level.unpacked_container_items(pos).into_iter().enumerate().map(move |(slot, stack)| (pos, slot, stack.filter(|stack| !stack.is_empty())))
    })
}

fn store_plan(level: &Level, container: &[Pos], held: &ItemStack) -> (Vec<SlotWrite>, Option<ItemStack>) {
    let mut writes = Vec::new();
    let mut held = held.clone();
    for (pos, slot, stack) in container_slots(level, container) {
        let Some(stack) = stack else {
            writes.push((pos, slot, Some(held)));
            return (writes, None);
        };
        if stack.same_item_same_components(&held) && stack.count < stack.max_stack_size() {
            let room = stack.max_stack_size() - stack.count;
            let added = room.min(held.count);
            writes.push((pos, slot, Some(stack.copy_with_count(stack.count + added))));
            held.count -= room;
            if held.count <= 0 {
                return (writes, None);
            }
        }
    }
    (writes, Some(held))
}

fn chest_entity(level: &Level, pos: Pos) -> bool {
    level.block_entity(pos).is_some_and(|entity| matches!(type_name(entity.kind), CHEST | TRAPPED_CHEST))
}

impl MobCtx<'_> {
    fn level_ref(&self) -> &Level {
        &self.me.world.levels[self.me.level]
    }

    fn copper(&mut self) -> Option<&mut super::CopperGolem> {
        match self.golem.as_mut()? {
            GolemCtx::Copper(copper) => Some(copper),
            _ => None,
        }
    }

    fn held(&self) -> Option<&ItemStack> {
        self.equipment.get(EquipmentSlot::MainHand).filter(|stack| !stack.is_empty())
    }

    fn cat_sitting_on(&self, pos: Pos) -> bool {
        let area = cat_seat(pos);
        self.store.search(&area).into_iter().filter_map(|id| self.store.get(id)).any(|entity| sitting_cat(entity) && entity.bounding_box().intersects(&area))
    }

    fn container_at(&self, pos: Pos, state: BlockState) -> Option<Vec<Pos>> {
        let level = self.level_ref();
        if state.block().use_rule() == UseRule::Chest {
            return Some(chest_halves(level, state, pos, |pos| self.chest_blocked_at(pos))?.positions());
        }
        level.block_entity(pos)?.container()?;
        Some(vec![pos])
    }

    fn chest_blocked_at(&self, pos: Pos) -> bool {
        blocked_by_block(self.level_ref(), pos) || self.cat_sitting_on(pos)
    }

    fn has_chest_users(&self, pos: Pos) -> bool {
        let level = self.level_ref();
        let search = level.container_user_search(pos);
        let players = level.player_container_users().any(|user| user.opened.contains(&pos) && user.bounds.intersects(&search));
        players
            || self.store.search(&search).into_iter().filter_map(|id| self.store.get(id)).filter_map(|entity| container_user(entity, level)).any(|user| user.opened.contains(&pos))
    }

    fn own_box(&self) -> Aabb {
        self.me.body.area(self.me.size)
    }
}

impl TransportView for MobCtx<'_> {
    fn picking_up_items(&self) -> bool {
        self.held().is_none()
    }

    fn chest_entities_near(&self, [center_x, center_z]: [i32; 2], radius: i32) -> Vec<Pos> {
        let level = self.level_ref();
        let mut found = Vec::new();
        for z in center_z - radius..=center_z + radius {
            for x in center_x - radius..=center_x + radius {
                let chests = level.chunk_block_entities((x, z)).into_iter().filter(|entity| matches!(type_name(entity.kind), CHEST | TRAPPED_CHEST));
                found.extend(chests.map(|entity| entity.pos));
            }
        }
        found
    }

    fn transport_target_at(&self, pos: Pos) -> Option<TransportTarget> {
        let level = self.level_ref();
        let entity = level.block_entity(pos)?;
        let state = entity.state;
        self.container_at(pos, state)?;
        let locked = entity.container().is_some_and(|container| is_locked(container.lock.as_ref()));
        let block = state.block();
        let source = has_tag(state, SOURCE_TAG);
        let destination = matches!(block.name(), CHEST | TRAPPED_CHEST);
        Some(TransportTarget { pos, state: u32::from(state.id()), entity: entity.serial, source, destination, locked })
    }

    fn connected_targets(&self, target: &TransportTarget) -> Vec<TransportTarget> {
        let state = BlockState::from_id(target.state as u16).expect("targets hold real states");
        let connected = connected_chest(state, target.pos);
        let mut targets = vec![target.clone()];
        targets.extend(connected.and_then(|pos| self.transport_target_at(pos)));
        targets
    }

    fn target_container(&self, target: &TransportTarget) -> Option<Vec<Pos>> {
        let state = BlockState::from_id(target.state as u16).expect("targets hold real states");
        self.container_at(target.pos, state)
    }

    fn target_unchanged(&self, target: &TransportTarget) -> bool {
        self.level_ref().block_entity(target.pos).is_some_and(|entity| entity.serial == target.entity)
    }

    fn chest_blocked(&self, pos: Pos) -> bool {
        self.chest_blocked_at(pos)
    }

    fn path_finished(&self) -> bool {
        self.navigation.path.path().is_some_and(|path| path.is_done())
    }

    fn transport_path_end(&mut self, target: Pos) -> Option<Option<Pos>> {
        if let Some(path) = self.navigation.path.path() {
            return Some(path.end_node().map(|node| [node.x, node.y, node.z]));
        }
        let created = self.navigate(|path, view, cache, walker| path.create_path_to(view, Some(cache), walker, target, 0))?;
        Some(created.end_node().map(|node| [node.x, node.y, node.z]))
    }

    fn middle_of(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let area = self.own_box();
        [x, y + area.size_along(1) / 2.0, z]
    }

    fn within_target_distance(&self, target: &TransportTarget, distance: f64, from: [f64; 3]) -> bool {
        let Some(state) = BlockState::from_id(target.state as u16) else {
            return false;
        };
        let area = self.own_box();
        let half = [0, 1, 2].map(|axis| area.size_along(axis) / 2.0);
        let moved = Aabb::new([0, 1, 2].map(|axis| from[axis] - half[axis]), [0, 1, 2].map(|axis| from[axis] + half[axis]));
        let shape = collision_shape(state, self.level_ref(), target.pos, &CollisionContext::empty()).bounds();
        shape.inflate([distance, 0.5, distance]).moved_to_block(target.pos).intersects(&moved)
    }

    fn sees_any_side(&self, target: Pos, from: [f64; 3]) -> bool {
        let center = target.map(|axis| f64::from(axis) + 0.5);
        SIDES.iter().any(|side| {
            let to = [0, 1, 2].map(|axis| center[axis] + side[axis]);
            let hit = self.level_ref().clip_colliders_for(from, to, &self.collision_context());
            !hit.miss && hit.pos == target
        })
    }

    fn is_passenger(&self) -> bool {
        self.passenger
    }

    fn container_empty(&self, container: &[Pos]) -> bool {
        container_slots(self.level_ref(), container).all(|(_, _, stack)| stack.is_none())
    }

    fn container_has_held_item(&self, container: &[Pos]) -> bool {
        let Some(held) = self.held() else {
            return false;
        };
        container_slots(self.level_ref(), container).any(|(_, _, stack)| stack.is_some_and(|stack| stack.is_same_item(held)))
    }

    fn pick_up_items(&mut self, container: &[Pos], max_count: i32) {
        let found = container_slots(self.level_ref(), container).find_map(|(pos, slot, stack)| stack.map(|stack| (pos, slot, stack)));
        let Some((pos, slot, mut rest)) = found else {
            return;
        };
        let taken = rest.split(rest.count.min(max_count));
        let writes = vec![(pos, slot, (!rest.is_empty()).then_some(rest))];
        self.effects.push(Effect::Copper(Box::new(CopperAct::Transfer { writes, changed: container.to_vec() })));
        self.effects.push(Effect::Wield(EquipmentSlot::MainHand, Some(taken)));
        self.effects.push(Effect::DropChance(EquipmentSlot::MainHand, GUARANTEED_DROP_CHANCE));
    }

    fn put_down_items(&mut self, container: &[Pos]) -> bool {
        let Some(held) = self.held().cloned() else {
            return true;
        };
        let (writes, left) = store_plan(self.level_ref(), container, &held);
        self.effects.push(Effect::Copper(Box::new(CopperAct::Transfer { writes, changed: container.to_vec() })));
        let emptied = left.is_none();
        self.effects.push(Effect::Wield(EquipmentSlot::MainHand, left));
        emptied
    }

    fn set_horizontal_delta_zero(&mut self) {
        let [_, y, _] = self.me.body.delta;
        self.me.body.delta = [0.0, y, 0.0];
    }

    fn set_path_below_surface(&mut self, allowed: bool) {
        self.navigation.path.set_can_path_to_targets_below_surface(allowed);
    }

    fn on_start_travelling(&mut self) {
        copper_golem::on_start_travelling(self);
    }

    fn on_target_interaction(&mut self, interaction: Interaction, target: &TransportTarget, ticks: i32) {
        copper_golem::on_target_interaction(self, interaction, target, ticks);
    }

    fn should_queue_for(&self, target: &TransportTarget) -> bool {
        chest_entity(self.level_ref(), target.pos) && self.has_chest_users(target.pos)
    }
}

impl CopperGolemView for MobCtx<'_> {
    fn set_golem_state(&mut self, state: GolemState) {
        self.synched.push(state_value(state));
    }

    fn open_container(&mut self, container: &[Pos]) {
        self.effects.push(Effect::Copper(Box::new(CopperAct::Open(container.to_vec()))));
    }

    fn close_container_if_open(&mut self, container: &[Pos]) {
        let [pos] = container else {
            return;
        };
        let level = self.level_ref();
        let Some(opened) = self.golem.as_ref().and_then(|golem| match golem {
            GolemCtx::Copper(copper) => copper.opened_chest,
            _ => None,
        }) else {
            return;
        };
        let open = level.opening(*pos) == Some(Opening::Chest)
            && chest_entity(level, *pos)
            && opened_positions(level, opened).contains(pos)
            && self.own_box().intersects(&level.container_user_search(*pos));
        if open {
            self.effects.push(Effect::Copper(Box::new(CopperAct::Close(*pos))));
        }
    }

    fn set_opened_chest(&mut self, pos: Option<Pos>) {
        if let Some(copper) = self.copper() {
            copper.opened_chest = pos;
        }
    }

    fn play_golem_sound(&mut self, sound: GolemSound) {
        let name = match sound {
            GolemSound::ItemGet => ITEM_GET,
            GolemSound::ItemNoGet => ITEM_NO_GET,
            GolemSound::ItemDrop => ITEM_DROP,
            GolemSound::ItemNoDrop => ITEM_NO_DROP,
        };
        self.mob_sound(name, 1.0);
    }
}
