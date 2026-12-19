use calcite_data::game_rule_ids::BLOCK_DROPS;
use calcite_data::{AfterBreakRule, ExperienceRange, entity_type_id};
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;

use super::enchanted::{item_scene, weapon_value};
use super::enchanted_conditions::tool_checks;
use super::entities::{Behavior, Entity, OrbAwards, create_entity};
use super::play::breaking::has_enchantment_tagged;
use super::play::{BlockDrop, InteractDrop};
use super::{Game, Shared};
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::drops::{ItemDrop, LootBreaker, Motion, center, sample_experience, spawner_experience};

const ITEM_ENTITY: &str = "minecraft:item";
const SILVERFISH: &str = "minecraft:silverfish";
const PREVENTS_INFESTED_SPAWNS: &str = "minecraft:prevents_infested_spawns";
const SPAWN_ANIM_EVENT: u8 = 20;
const BLOCK_EXPERIENCE: &str = "minecraft:block_experience";
const SPREAD: f64 = 0.2;
const LIFT: f64 = 0.2;
pub(in crate::game) const PICKUP_DELAY: i32 = 10;

fn block_experience(place: &Level, tool: &ItemStack, amount: i32) -> i32 {
    weapon_value(tool, BLOCK_EXPERIENCE, &item_scene(tool.item), &mut tool_checks(place, tool), amount as f32) as i32
}

pub fn interact_loot(shared: &mut Shared, level: usize, drop: &InteractDrop) -> Vec<ItemStack> {
    crate::uncaught::uncaught(shared.world.levels[level].roll_loot(&drop.table, (drop.state, drop.pos), &drop.tool, LootBreaker::Known(&drop.user), None))
}

pub fn interact_drops(shared: &mut Shared, level: usize, drop: &InteractDrop) -> Vec<Entity> {
    let block_drops = shared.world.rules.boolean(BLOCK_DROPS);
    let mut entities = Vec::new();
    for stack in interact_loot(shared, level, drop) {
        let popper = &mut shared.world.levels[level];
        let (position, delta) = match drop.face {
            Some(face) => {
                let (position, delta) = popper.pop_from_face(drop.pos, face);
                (position, Some(delta))
            }
            None => (popper.pop_position(drop.pos), None),
        };
        if stack.is_empty() || !block_drops {
            continue;
        }
        entities.extend(item_entity(shared, position, delta, stack, PICKUP_DELAY));
    }
    entities
}

pub fn item_entity(shared: &Shared, position: [f64; 3], delta: Option<[f64; 3]>, stack: ItemStack, pickup_delay: i32) -> Option<Entity> {
    let kind = entity_type_id(ITEM_ENTITY).expect("vanilla has item entities");
    let mut entity = create_entity(kind, shared.next_entity_id())?;
    entity.body.position = position;
    entity.body.delta = delta.unwrap_or_else(|| {
        let delta_x = entity.random.next_double() * SPREAD - SPREAD / 2.0;
        let delta_z = entity.random.next_double() * SPREAD - SPREAD / 2.0;
        [delta_x, LIFT, delta_z]
    });
    let Behavior::Item(item) = &mut entity.behavior else {
        return None;
    };
    if stack.is_empty() {
        item.stack = stack;
    } else {
        item.set_stack(&mut entity.data, stack);
    }
    item.pickup_delay = pickup_delay;
    Some(entity)
}

impl Game {
    pub(super) fn drop_resources(&mut self, level: usize, drop: BlockDrop) {
        let BlockDrop { state, pos, tool, block_entity, mut breaker } = drop;
        self.resolve_loot_texts(&mut breaker);
        let tool = tool.unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()));
        self.shared.world.levels[level].drop_block_loot(state, pos, &tool, LootBreaker::Known(&breaker), block_entity.as_ref());
        self.spawn_block_drops(level);
        match state.block().after_break_rule() {
            AfterBreakRule::Experience(range) => self.drop_experience(level, pos, &tool, range),
            AfterBreakRule::Spawner => self.drop_spawner_experience(level, pos),
            AfterBreakRule::Infestation if !has_enchantment_tagged(&tool, PREVENTS_INFESTED_SPAWNS) => self.spawn_infestation(level, pos),
            AfterBreakRule::Infestation | AfterBreakRule::Nothing => {}
        }
    }

    pub(in crate::game) fn spawn_infestation(&mut self, level: usize, pos: Pos) {
        if !self.shared.world.rules.boolean(BLOCK_DROPS) {
            return;
        }
        let Some(mut silverfish) = entity_type_id(SILVERFISH)
            .filter(|&kind| crate::game::spawn_eggs::can_spawn(kind, self.shared.difficulty()))
            .and_then(|kind| create_entity(kind, self.shared.next_entity_id()))
        else {
            return;
        };
        let [x, y, z] = pos.map(f64::from);
        silverfish.snap_to([x + 0.5, y, z + 0.5]);
        silverfish.body.rotation = [0.0, 0.0];
        let id = silverfish.id;
        self.spawn_entity(level, silverfish);
        self.send_to_entity_trackers(level, id, &calcite_protocol::play::entity_event(id, SPAWN_ANIM_EVENT));
    }

    pub(in crate::game) fn spawn_block_drops(&mut self, level: usize) {
        if !self.shared.world.levels[level].has_drops() {
            return;
        }
        for drop in self.shared.world.levels[level].take_drops() {
            self.spawn_block_drop(level, drop);
        }
    }

    pub(super) fn spawn_block_drop(&mut self, level: usize, ItemDrop { position, stack, motion }: ItemDrop) {
        let (delta, pickup_delay) = match motion {
            Motion::Thrown(delta) => (Some(delta), 0),
            Motion::Popped if !self.shared.world.rules.boolean(BLOCK_DROPS) => return,
            Motion::Popped | Motion::Dropped => (None, PICKUP_DELAY),
        };
        if stack.is_empty() {
            return;
        }
        if let Some(entity) = item_entity(&self.shared, position, delta, stack, pickup_delay) {
            self.spawn_entity(level, entity);
        }
    }

    fn drop_spawner_experience(&mut self, level: usize, pos: Pos) {
        let experience = spawner_experience(&mut self.shared.world.levels[level].random);
        self.pop_block_experience(level, pos, experience);
    }

    fn drop_experience(&mut self, level: usize, pos: Pos, tool: &ItemStack, range: ExperienceRange) {
        let sampled = sample_experience(range, &mut self.shared.world.levels[level].random);
        let experience = block_experience(&self.shared.world.levels[level], tool, sampled);
        if experience > 0 {
            self.pop_block_experience(level, pos, experience);
        }
    }

    pub(in crate::game) fn pop_block_experience(&mut self, level: usize, pos: Pos, amount: i32) {
        if self.shared.world.rules.boolean(BLOCK_DROPS) {
            self.award_experience(level, (center(pos), [0.0; 3]), amount);
        }
    }

    pub(in crate::game) fn award_experience(&mut self, level: usize, at: ([f64; 3], [f64; 3]), amount: i32) {
        let Game { entities, shared, .. } = self;
        let (world, ids) = shared.world_and_ids();
        let mut awards = OrbAwards { store: &mut entities[level], ids, spawned: Vec::new() };
        awards.award_toward(world, level, at, amount);
        let spawned = awards.spawned;
        self.track_spawned(level, &spawned);
    }

    pub(super) fn track_spawned(&mut self, level: usize, spawned: &[i32]) {
        for &id in spawned {
            self.start_tracking_entity(level, id, None);
        }
    }
}
