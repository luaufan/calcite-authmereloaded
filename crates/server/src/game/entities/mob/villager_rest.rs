use calcite_ai::brain::MemoryKind;
use calcite_ai::brain::behaviors::{DoorUser, DoorUserView, PathStep};
use calcite_ai::brain::mobs::villager::RestView;
use calcite_ai::brain::poi_sensors::BedSeer;
use calcite_data::entity_data_ids::LIVING_ENTITY_SLEEPING_POS_ID;
use calcite_physics::entity_can_stand_on;

use super::state;
use super::view::MobCtx;
use crate::game::entities::data::POSE;
use crate::game::entities::mob_sleep::{SLEEPING, sleeping_value};
use crate::game::entities::tick::Effect;
use crate::physics::no_collision_for;
use calcite_pathfinding::Path;

const MOB_DOORS: &str = "minecraft:mob_interactable_doors";
const JUMPABLE_BEDS: &str = "minecraft:villager_babies_can_jump_on_bed";
const OPEN: &str = "open";

fn step_of(path: Option<&Path>) -> Option<PathStep> {
    let path = path.filter(|path| !path.not_started() && !path.is_done())?;
    let next = path.next_node_index();
    let at = |index: usize| {
        let node = path.node(index);
        [node.x, node.y, node.z]
    };
    Some(PathStep { previous: (next > 0).then(|| at(next - 1)), next: (next < path.node_count()).then(|| at(next)) })
}

impl DoorUserView for MobCtx<'_> {
    fn door_user(&self) -> DoorUser {
        DoorUser { kind: self.kind as u32, position: self.me.body.position }
    }

    fn nearby_door_user(&self, id: i32) -> Option<DoorUser> {
        let entity = self.store.get(id)?;
        Some(DoorUser { kind: entity.kind as u32, position: entity.body.position })
    }

    fn path_step(&self) -> Option<PathStep> {
        step_of(self.navigation.path.remembered_path())
    }

    fn path_step_of(&self, id: i32) -> Option<PathStep> {
        let other = state(self.store.get(id)?)?;
        let remembers = other.thinker.as_deref().is_some_and(|thinker| thinker.mind.memories.has(MemoryKind::Path));
        step_of(other.navigation.path.remembered_path().filter(|_| remembers))
    }

    fn mob_door_open(&self, pos: [i32; 3]) -> Option<bool> {
        let state = self.me.world.block_state(self.me.level, pos);
        state.is_in_tag(MOB_DOORS).then(|| crate::world::interaction::is_true(state, OPEN))
    }

    fn set_mob_door_open(&mut self, pos: [i32; 3], open: bool) {
        self.strike(Effect::DoorOpen(pos, open));
    }
}

impl RestView for MobCtx<'_> {
    fn passenger(&self) -> bool {
        self.passenger
    }

    fn start_sleeping(&mut self, bed: [i32; 3]) -> bool {
        let level = &self.me.world.levels[self.me.level];
        if level.sleep_height(level.block(bed), bed).is_none() {
            return false;
        }
        self.synched.push((POSE, calcite_protocol::play::EntityValue::Pose(SLEEPING)));
        self.synched.push((LIVING_ENTITY_SLEEPING_POS_ID, sleeping_value(Some(bed))));
        self.strike(Effect::StartSleeping(bed));
        true
    }

    fn stop_sleeping(&mut self) {
        let Some(bed) = self.sleeping_pos() else {
            return;
        };
        self.woken = Some(bed);
    }

    fn homes_around(&mut self, radius: i32) -> Vec<([i32; 3], i32)> {
        BedSeer::homes_in_range(self, radius)
    }

    fn sky_visible(&self, pos: [i32; 3]) -> bool {
        self.me.world.levels[self.me.level].can_see_sky(pos)
    }

    fn can_stand_on(&self, pos: [i32; 3]) -> bool {
        let level = &self.me.world.levels[self.me.level];
        let context = self.collision_context();
        level.is_in_valid_bounds(pos) && level.has_chunk_at(pos) && entity_can_stand_on(level.block(pos), level, pos, &context)
    }

    fn fits(&self) -> bool {
        let context = self.collision_context();
        no_collision_for(self.me.world, self.me.level, self.me.body.area(self.me.size), &context)
    }

    fn shuffle_blocks(&mut self, blocks: &mut [[i32; 3]]) {
        super::collections_random::collections_shuffle(blocks);
    }

    fn jumpable_bed(&self, pos: [i32; 3]) -> bool {
        self.me.world.block_state(self.me.level, pos).is_in_tag(JUMPABLE_BEDS)
    }

    fn jump(&mut self) {
        self.controls.jump.jump();
    }
}
