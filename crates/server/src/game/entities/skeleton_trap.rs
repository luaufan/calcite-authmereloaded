use calcite_data::entity_type_id;
use calcite_items::EquipmentSlot;

use super::entity::{Behavior, Entity};
use super::mob::{self, Circumstances, NoHost, SpawnReason};
use super::{create_entity, default_stack, riding};
use crate::game::Game;

const SKELETON: &str = "minecraft:skeleton";
const SKELETON_HORSE: &str = "minecraft:skeleton_horse";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const IRON_HELMET: &str = "minecraft:iron_helmet";
const INVULNERABLE_TICKS: i32 = 60;
const ENCHANTED_SLOTS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::Head];

impl Game {
    pub(super) fn spring_trap(&mut self, level: usize, id: i32, spring: &mob::equine::TrapSpring) {
        let Some(horse) = self.entities[level].get_mut(id) else {
            return;
        };
        mob::equine::disarm(horse);
        let position = horse.body.position;
        self.flash_trap(level, position);
        let Some(pushes) = spring.pushes else {
            return;
        };
        let spawn = self.trap_circumstances(level, position);
        let Some(mut rider) = self.trap_skeleton(level, &spawn, position) else {
            return;
        };
        if let Some(horse) = self.entities[level].get_mut(id) {
            riding::mount(&mut rider, horse);
        }
        self.spawn_entity(level, rider);
        for push in pushes {
            let Some(mut mount) = self.trap_horse(level, &spawn, position) else {
                continue;
            };
            let Some(mut rider) = self.trap_skeleton(level, &spawn, position) else {
                continue;
            };
            riding::mount(&mut rider, &mut mount);
            mount.body.push([push[0], 0.0, push[1]]);
            self.spawn_entity(level, mount);
            self.spawn_entity(level, rider);
        }
    }

    fn trap_circumstances(&self, level: usize, position: [f64; 3]) -> Circumstances<'static> {
        let world = &self.shared.world;
        let block = position.map(|value| value.floor() as i32);
        let hazard = mob::Hazard { difficulty: world.difficulty, effective: world.effective_difficulty(level, block) };
        Circumstances { biome: world.levels[level].biome_id(block), reason: SpawnReason::Triggered, hazard, spot: mob::Spot::default() }
    }

    fn flash_trap(&mut self, level: usize, position: [f64; 3]) {
        let Some(mut bolt) = entity_type_id(LIGHTNING_BOLT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        bolt.snap_to(position);
        if let Behavior::Lightning(state) = &mut bolt.behavior {
            state.visual_only = true;
        }
        self.spawn_entity(level, bolt);
    }

    fn trap_horse(&mut self, level: usize, spawn: &Circumstances, position: [f64; 3]) -> Option<Entity> {
        let mut horse = create_entity(entity_type_id(SKELETON_HORSE)?, self.shared.next_entity_id())?;
        mob::finalize_spawn_in(&mut horse, spawn, &mut self.shared.world.levels[level].random, &mut None, &mut NoHost);
        horse.snap_to(position);
        horse.invulnerable_time = INVULNERABLE_TICKS;
        mob::equine::tame_adult(&mut horse);
        Some(horse)
    }

    fn trap_skeleton(&mut self, level: usize, spawn: &Circumstances, position: [f64; 3]) -> Option<Entity> {
        let mut skeleton = create_entity(entity_type_id(SKELETON)?, self.shared.next_entity_id())?;
        mob::finalize_spawn_in(&mut skeleton, spawn, &mut self.shared.world.levels[level].random, &mut None, &mut NoHost);
        skeleton.snap_to(position);
        skeleton.invulnerable_time = INVULNERABLE_TICKS;
        let Entity { behavior, random, .. } = &mut skeleton;
        let state = mob::mob_mut(behavior);
        state.persistence_required = true;
        if state.equipment.get(EquipmentSlot::Head).is_none() {
            state.equipment.set(EquipmentSlot::Head, default_stack(IRON_HELMET));
        }
        for slot in ENCHANTED_SLOTS {
            let Some(mut stack) = state.equipment.get(slot).cloned() else {
                continue;
            };
            stack.clear_enchantments();
            mob::enchant_from_provider(&mut stack, random, &spawn.hazard);
            state.equipment.set(slot, Some(stack));
        }
        Some(skeleton)
    }
}
