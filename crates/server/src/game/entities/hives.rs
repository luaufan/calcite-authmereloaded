use calcite_data::{BlockState, entity_type_id, tags};
use calcite_nbt::Tag;
use calcite_random::RandomSource;

use super::loading::load_tree;
use super::mob::{self, BeeEntering};
use crate::world::block_entities::{HiveRelease, Release, ReleaseStatus};
use calcite_physics::Aabb;
use super::vibrations::vibration_source;
use crate::game::Game;
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;
use crate::world::game_events::{BLOCK_CHANGE, Context};

const ENTER_SOUND: &str = "minecraft:block.beehive.enter";
const EXIT_SOUND: &str = "minecraft:block.beehive.exit";
const ENTITY_TYPES: &str = "minecraft:entity_type";
const INHABITORS: &str = "minecraft:beehive_inhabitors";
const BEEHIVES: &str = "minecraft:beehives";
const HONEY_LEVEL: &str = "honey_level";
const MAX_HONEY: usize = 5;
const DOUBLE_HONEY_ODDS: i32 = 100;
const SPAWN_GAP: f64 = 0.55;
const PROVOKE_RANGE_SQUARED: f64 = 16.0;
const ANGER_REACH: [f64; 3] = [8.0, 6.0, 8.0];
const BLOCKS: i32 = 4;
const GROWTH_EVENT: i32 = 2011;
const GROWTH_PARTICLES: i32 = 15;

impl Game {
    pub(super) fn enter_hive(&mut self, level: usize, id: i32, entering: BeeEntering) -> bool {
        let Some(source) = self.entities[level].get(id).map(vibration_source) else {
            return false;
        };
        if !self.shared.world.levels[level].hive_has_room(entering.hive) {
            return false;
        }
        self.stop_entity_riding(level, id);
        self.eject_passengers(level, id);
        self.drop_leash(level, id, true, true);
        if !self.shared.world.levels[level].add_occupant(entering.hive, entering.occupant, entering.flower) {
            return false;
        }
        let corner = entering.hive.map(f64::from);
        self.play_footstep(level, &Footstep { sound: sound_id(ENTER_SOUND).into(), volume: 1.0, pitch: 1.0, position: corner }, BLOCKS, None);
        let world = &mut self.shared.world.levels[level];
        let state = world.block(entering.hive);
        world.block_game_event(BLOCK_CHANGE, entering.hive, Context::of(Some(source), Some(state)));
        self.discard_entity(level, id);
        self.shared.world.levels[level].mark_block_entity_changed(entering.hive);
        true
    }

    pub(super) fn bee_grow(&mut self, level: usize, block: [i32; 3], state: BlockState, flags: u32) {
        let world = &mut self.shared.world.levels[level];
        if flags == crate::world::blocks::UPDATE_CLIENTS {
            world.set_block(block, state, flags);
            world.level_event(GROWTH_EVENT, block, GROWTH_PARTICLES);
        } else {
            world.level_event(GROWTH_EVENT, block, GROWTH_PARTICLES);
            world.set_block(block, state, flags);
        }
        self.send_level_events(level);
    }

    pub(in crate::game) fn release_bees(&mut self, level: usize, release: HiveRelease) -> usize {
        let mut released: Vec<(usize, i32)> = Vec::new();
        let mut failed: Vec<(usize, Tag)> = Vec::new();
        for bee in &release.releases {
            match self.release_bee(level, &release, bee) {
                Some(id) => released.push((bee.index, id)),
                None => failed.push((bee.index, bee.occupant.clone())),
            }
        }
        let unspawned = failed.len();
        if release.status == ReleaseStatus::Ticked {
            self.shared.world.levels[level].finish_hive_release(release.pos, released.iter().map(|(index, _)| *index).collect());
        } else {
            let taken: Vec<usize> = release.releases.iter().map(|bee| bee.index).collect();
            self.shared.world.levels[level].restore_hive_occupants(release.pos, &taken, failed);
        }
        if let Some(player) = release.player {
            self.provoke_released(level, player, release.sedated, &released);
        }
        self.send_level_events(level);
        unspawned
    }

    fn provoke_released(&mut self, level: usize, player: u128, sedated: bool, released: &[(usize, i32)]) {
        let Some((target, position)) = self.in_game().find(|(_, found)| found.uuid() == player && found.level_index() == level).map(|(_, found)| (found.entity_id(), found.position())) else {
            return;
        };
        for (_, id) in released {
            let Some(entity) = self.entities[level].get_mut(*id) else {
                continue;
            };
            let distance: f64 = entity.body.position.iter().zip(position).map(|(&from, to)| (from - to) * (from - to)).sum();
            if distance <= PROVOKE_RANGE_SQUARED {
                mob::fauna::provoke_released(entity, (!sedated).then_some(target));
            }
        }
    }

    pub(in crate::game) fn anger_nearby_bees(&mut self, level: usize, pos: [i32; 3]) {
        let corner = pos.map(f64::from);
        let area = Aabb { min: [corner[0] - ANGER_REACH[0], corner[1] - ANGER_REACH[1], corner[2] - ANGER_REACH[2]], max: [corner[0] + 1.0 + ANGER_REACH[0], corner[1] + 1.0 + ANGER_REACH[1], corner[2] + 1.0 + ANGER_REACH[2]] };
        let bees: Vec<i32> = self.entities[level].search(&area).into_iter().filter(|id| self.entities[level].get(*id).is_some_and(mob::fauna::is_bee)).collect();
        if bees.is_empty() {
            return;
        }
        let players: Vec<i32> = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && !player.is_spectator() && player.bounding_box(&self.shared).intersects(&area))
            .map(|(_, player)| player.entity_id())
            .collect();
        if players.is_empty() {
            return;
        }
        for bee in bees {
            if self.mob_target(crate::game::commands::Target::Entity(level, bee)).is_some() {
                continue;
            }
            let chosen = players[self.shared.world.levels[level].random.next_int_bounded(players.len() as i32) as usize];
            if let Some(entity) = self.entities[level].get_mut(bee) {
                mob::fauna::provoke_released(entity, Some(chosen));
            }
        }
    }

    fn release_bee(&mut self, level: usize, hive: &HiveRelease, bee: &Release) -> Option<i32> {
        let tag = mob::fauna::without_ignored_tags(bee.entity_data.clone());
        let kind = tag.string("id").and_then(entity_type_id)?;
        if !tags().get(ENTITY_TYPES, INHABITORS).is_some_and(|types| types.contains(&(kind as u32))) {
            return None;
        }
        let difficulty = self.shared.difficulty();
        let shared = &mut self.shared;
        let mut tree = load_tree(kind, &tag, None, &mut *shared, difficulty)?;
        let mut entity = tree.swap_remove(0);
        let leaving = mob::fauna::Leaving { hive: hive.pos, ticks_in_hive: bee.ticks_in_hive, flower: hive.flower, honey_delivered: bee.honey_delivered };
        mob::fauna::leave_hive(&mut entity, &leaving, &mut self.shared.world.levels[level].random);
        if bee.honey_delivered {
            self.add_honey(level, hive.pos, hive.state);
        }
        let size = entity.size();
        let gap = if hive.front_blocked { 0.0 } else { SPAWN_GAP + f64::from(size.width / 2.0) };
        let [x, y, z] = hive.pos.map(f64::from);
        let facing = hive.facing.map(f64::from);
        entity.snap_to([x + 0.5 + gap * facing[0], y + 0.5 - f64::from(size.height / 2.0), z + 0.5 + gap * facing[2]]);
        let source = vibration_source(&entity);
        let world = &mut self.shared.world.levels[level];
        world.play_sound(sound_id(EXIT_SOUND), hive.pos, 1.0, 1.0);
        let state = world.block(hive.pos);
        world.block_game_event(BLOCK_CHANGE, hive.pos, Context::of(Some(source), Some(state)));
        self.send_level_events(level);
        let id = entity.id;
        self.add_with_uuid(level, entity).then_some(id)
    }

    fn add_honey(&mut self, level: usize, pos: [i32; 3], state: BlockState) {
        let Some(property) = state.block().property(HONEY_LEVEL).filter(|_| state.is_in_tag(BEEHIVES)) else {
            return;
        };
        let honey = state.value(property).unwrap_or(0);
        if honey >= MAX_HONEY {
            return;
        }
        let world = &mut self.shared.world.levels[level];
        let mut increase = if world.random.next_int_bounded(DOUBLE_HONEY_ODDS) == 0 { 2 } else { 1 };
        if honey + increase > MAX_HONEY {
            increase -= 1;
        }
        if let Some(filled) = state.with(property, honey + increase) {
            world.set_block(pos, filled, crate::world::blocks::UPDATE_ALL);
        }
    }
}
