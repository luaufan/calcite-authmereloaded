use calcite_data::effect_ids::{BAD_OMEN, TRIAL_OMEN};
use calcite_items::ItemStack;
use calcite_loot::{LootParams, loot_table, roll};
use calcite_physics::{ClipBlock, ClipFluid};
use calcite_protocol::play::pack_position;
use calcite_random::{LegacyRandom, RandomSource};

use crate::game::Game;
use crate::game::entities::ominous_spawner::OMINOUS_ITEM_SPAWNER;
use crate::game::entities::{Behavior, create_entity, mob};
use crate::game::play::EffectInstance;
use crate::messages::ConnectionId;
use crate::world::block_entities::TrialSpawnerConfig;
use crate::world::explorer_maps::Exploring;
use crate::world::interaction::block_center;
use crate::world::blocks::sound_event;
use crate::world::spawner::weighted_pick;
use crate::world::trial_spawner::has_potentials;
use calcite_data::entity_type_id;
use calcite_java::{hash_map_order, uuid_hash};

type Pos = [i32; 3];

const OMINOUS_EVENT: i32 = 3020;
const SPAWNER_TURNED: i32 = 1;
const PLAYER_TURNED: i32 = 0;
const FLAMES_EVENT: i32 = 3012;
const NORMAL_FLAME: i32 = 0;
const OMEN_TICKS_PER_LEVEL: i32 = 18000;
const ITEM_SPAWNER_INTERVAL: i64 = 160;
const SPAWN_DELAY: (i32, i32) = (60, 120);
const SPAWN_RISE: f32 = 2.0;
const SPAWN_RISE_SPREAD: i32 = 4;
const LOW_RESOLUTION: [f32; 3] = [30.0, 20.0, 30.0];
const SPAWN_ITEM_BEGIN: &str = "minecraft:block.trial_spawner.spawn_item_begin";

#[derive(PartialEq, Eq)]
enum Omen {
    Trial,
    Bad,
}

fn in_hash_order(uuids: &[u128]) -> Vec<u128> {
    let hashes: Vec<i32> = uuids.iter().map(|&uuid| uuid_hash(uuid)).collect();
    hash_map_order(&hashes).into_iter().map(|index| uuids[index]).collect()
}

fn low_resolution_seed(seed: i64, pos: Pos) -> i64 {
    let scaled: [i32; 3] = std::array::from_fn(|axis| (pos[axis] as f32 / LOW_RESOLUTION[axis]).floor() as i32);
    seed.wrapping_add(pack_position(scaled))
}

impl Game {
    fn omened_player(&self, level: usize, sighted: &[u128]) -> Option<(ConnectionId, Omen)> {
        let mut bad = None;
        for &uuid in sighted {
            let Some(connection) = self.player_by_uuid(uuid).filter(|&connection| self.player(connection).is_some_and(|player| player.level_index() == level)) else {
                continue;
            };
            let Some(player) = self.player(connection) else {
                continue;
            };
            if player.effect(TRIAL_OMEN).is_some() {
                return Some((connection, Omen::Trial));
            }
            if player.effect(BAD_OMEN).is_some() {
                bad = Some(connection);
            }
        }
        bad.map(|connection| (connection, Omen::Bad))
    }

    pub(super) fn turn_trial_ominous(&mut self, level: usize, pos: Pos, sighted: &[u128]) -> bool {
        let Some((connection, omen)) = self.omened_player(level, sighted) else {
            return false;
        };
        if omen == Omen::Bad {
            let mut others = Vec::new();
            self.with_arena(connection, &mut others, |player, arena| {
                let Some(level) = player.effect(BAD_OMEN).map(|effect| effect.amplifier + 1) else {
                    return;
                };
                player.remove_effect(BAD_OMEN, arena);
                player.add_effect(EffectInstance::new(TRIAL_OMEN, OMEN_TICKS_PER_LEVEL * level, 0, false, true), arena);
            });
            self.broadcast_from(connection, &others);
            self.flush_signals(connection);
        }
        let Some(eye) = self.player(connection).map(|player| player.eye_position(&self.shared, true)) else {
            return false;
        };
        let here = &mut self.shared.world.levels[level];
        here.level_event(OMINOUS_EVENT, eye.map(|axis| axis.floor() as i32), PLAYER_TURNED);
        here.set_trial_ominous(pos);
        here.level_event(OMINOUS_EVENT, pos, SPAWNER_TURNED);
        self.reset_after_ominous(level, pos);
        true
    }

    fn reset_after_ominous(&mut self, level: usize, pos: Pos) {
        let Some(spawner) = self.shared.world.levels[level].trial_spawner(pos) else {
            return;
        };
        let mobs = in_hash_order(&spawner.current_mobs);
        let config = spawner.active_config(true);
        for uuid in mobs {
            let Some(id) = self.entities[level].entity_with_uuid(uuid) else {
                continue;
            };
            let Some(entity) = self.entities[level].get_mut(id) else {
                continue;
            };
            let (block, position) = (entity.body.block_position(), entity.body.position);
            let mut drops = Vec::new();
            if matches!(entity.behavior, Behavior::Mob(_)) {
                mob::drop_preserved_equipment(entity, &mut drops);
            }
            self.shared.world.levels[level].level_event(FLAMES_EVENT, block, NORMAL_FLAME);
            self.send_level_events(level);
            self.apply_entity_effects(level, id, position, drops);
            self.discard_entity(level, id);
        }
        let here = &mut self.shared.world.levels[level];
        let game_time = here.game_time();
        let Some(spawner) = here.trial_spawner_mut(pos) else {
            return;
        };
        if has_potentials(config.spawn_potentials()) {
            spawner.spawn_data = None;
        }
        spawner.total_mobs_spawned = 0;
        spawner.current_mobs.clear();
        spawner.next_mob_spawns_at = game_time + i64::from(config.ticks_between_spawn());
        here.mark_trial_updated(pos);
        if let Some(spawner) = here.trial_spawner_mut(pos) {
            spawner.cooldown_ends_at = game_time + ITEM_SPAWNER_INTERVAL;
        }
    }

    fn trial_dispensing(&mut self, level: usize, pos: Pos, config: &TrialSpawnerConfig) -> Vec<(ItemStack, i32)> {
        if let Some(dispensing) = self.shared.world.levels[level].trial_spawner(pos).and_then(|spawner| spawner.dispensing.clone()) {
            return dispensing;
        }
        let Some(table) = loot_table(config.ominous_drops()) else {
            return Vec::new();
        };
        let seed = self.shared.world.seed;
        let exploring = Exploring::new(&mut self.shared.world.levels[level]);
        let params = LootParams {
            state: None,
            origin: block_center(pos),
            tool: None,
            breaker: false,
            block_entity: None,
            explosion_radius: None,
            entity: None,
            level: &exploring,
            dynamic: &[],
            container: None,
            additional_cost: false,
            enchantment: None,
        };
        let mut random = LegacyRandom::new(low_resolution_seed(seed, pos));
        let drops = crate::uncaught::uncaught(roll(&table, &params, &mut random));
        drop(exploring);
        if drops.is_empty() {
            return Vec::new();
        }
        let dispensing: Vec<(ItemStack, i32)> = drops.into_iter().map(|drop| (drop.copy_with_count(1), drop.count)).collect();
        if let Some(spawner) = self.shared.world.levels[level].trial_spawner_mut(pos) {
            spawner.dispensing = Some(dispensing.clone());
        }
        dispensing
    }

    pub(super) fn spawn_ominous_item_spawner(&mut self, level: usize, pos: Pos) {
        let Some(config) = self.shared.world.levels[level].trial_spawner(pos).map(|spawner| spawner.active_config(true)) else {
            return;
        };
        let dispensing = self.trial_dispensing(level, pos, &config);
        let here = &mut self.shared.world.levels[level];
        let Some(item) = weighted_pick(&dispensing, &mut *here.random) else {
            return;
        };
        if item.is_empty() || here.trial_spawner(pos).is_none_or(|spawner| here.game_time() < spawner.cooldown_ends_at) {
            return;
        }
        let Some(spot) = self.item_spawner_spot(level, pos) else {
            return;
        };
        let Some(mut entity) = entity_type_id(OMINOUS_ITEM_SPAWNER).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        let here = &mut self.shared.world.levels[level];
        let delay = here.random.next_int_between_inclusive(SPAWN_DELAY.0, SPAWN_DELAY.1);
        if let Behavior::ItemSpawner(state) = &mut entity.behavior {
            state.spawn_item_after_ticks = i64::from(delay);
            state.set_item(&mut entity.data, item);
        }
        entity.body.position = spot;
        self.spawn_entity(level, entity);
        let here = &mut self.shared.world.levels[level];
        let pitch = (here.random.next_float() - here.random.next_float()) * 0.2 + 1.0;
        here.play_sound(sound_event(SPAWN_ITEM_BEGIN), spot.map(|axis| axis.floor() as i32), 1.0, pitch);
        let game_time = here.game_time();
        if let Some(spawner) = here.trial_spawner_mut(pos) {
            spawner.cooldown_ends_at = game_time + ITEM_SPAWNER_INTERVAL;
        }
    }

    fn item_spawner_spot(&mut self, level: usize, pos: Pos) -> Option<[f64; 3]> {
        let here = &self.shared.world.levels[level];
        let spawner = here.trial_spawner(pos)?;
        let center = block_center(pos);
        let reach = f64::from(spawner.player_range).powi(2);
        let near = |position: [f64; 3]| (0..3).map(|axis| (position[axis] - center[axis]).powi(2)).sum::<f64>() <= reach;
        let players: Vec<([f64; 3], f32)> = in_hash_order(&spawner.registered_players)
            .into_iter()
            .filter_map(|uuid| self.player_by_uuid(uuid))
            .filter_map(|connection| self.player(connection))
            .filter(|player| player.level_index() == level && !player.is_creative() && !player.is_spectator() && player.is_alive() && near(player.position()))
            .map(|player| (player.position(), player.dimensions(&self.shared).height))
            .collect();
        if players.is_empty() {
            return None;
        }
        let mob_ids = in_hash_order(&spawner.current_mobs);
        let random = &mut *self.shared.world.levels[level].random;
        let eligible: Vec<([f64; 3], f32)> = if random.next_boolean() {
            let store = &self.entities[level];
            mob_ids
                .into_iter()
                .filter_map(|uuid| store.entity_with_uuid(uuid).and_then(|id| store.get(id)))
                .filter(|entity| entity.is_alive() && near(entity.body.position))
                .map(|entity| (entity.body.position, entity.size().height))
                .collect()
        } else {
            players
        };
        let (position, height) = match eligible.len() {
            0 => return None,
            1 => eligible[0],
            count => eligible[random.next_int_bounded(count as i32) as usize],
        };
        let rise = f64::from(height + SPAWN_RISE + random.next_int_bounded(SPAWN_RISE_SPREAD) as f32);
        let here = &self.shared.world.levels[level];
        let hit = here.clip_with(position, [position[0], position[1] + rise, position[2]], ClipBlock::Visual, ClipFluid::None);
        let below = block_center(hit.pos);
        let down = [below[0], below[1] - 1.0, below[2]];
        let block = down.map(|axis| axis.floor() as i32);
        let shape = calcite_physics::block_collision_shape(here.block(block), here, block);
        shape.is_empty().then_some(down)
    }
}
