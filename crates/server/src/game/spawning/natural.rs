use std::cell::Cell;

use calcite_data::{Spawner, entity_types, mob_categories, mob_category, spawn_type};
use calcite_physics::entity_can_stand_on;
use calcite_random::RandomSource;
use calcite_world::{Clocks, HeightmapKind};

use super::mobs::{can_spawn_at, random_spawn_at};
use super::obstruction::{Obstacles, check_spawn_obstruction};
use super::placement::is_spawn_position_ok;
use super::rules::{RuleContext, check_spawn_rules, sample};
use super::state::{ChunkPos, NearPlayers, SpawnPlayer, SpawnState};
use super::tuning::tuning;
use crate::game::entities::mob::{
    CAMEL_HUSK, Circumstances, EQUINE_MAX_CLUSTER_SIZE, HAPPY_GHAST_MAX_CLUSTER_SIZE, Hazard, Jockey, MobKind, SpawnGroup, SpawnReason, Spot, add_follower, finalize_spawn_in, fish_of, remove_when_far_away,
    walk_target,
};
use crate::game::entities::{Behavior, Entities, Entity, StoreHost, create_entity, seat};
use crate::game::entity_collisions::no_hard_collision;
use crate::game::shared::next_id;
use crate::physics::{Aabb, Dimensions, Fluids, no_collision_in, no_collision_in_for};
use crate::world::Level;
use crate::world::level_random::LevelRandom;
use crate::world::interaction::within_bounds;

const FULL_TURN: f32 = 360.0;
const PEACEFUL: u8 = 0;
const HUSK: &str = "minecraft:husk";
const MISC: &str = "misc";

pub struct Spawning<'a> {
    pub level: &'a mut Level,
    pub respawn: Option<[i32; 3]>,
    pub entities: &'a mut Entities,
    pub players: &'a NearPlayers,
    pub difficulty: u8,
    pub clocks: &'a Clocks,
    pub ids: &'a Cell<i32>,
    pub spawned: Vec<i32>,
}

impl Spawning<'_> {
    fn add(&mut self, entity: Entity) {
        self.spawned.push(entity.id);
        self.entities.insert(entity);
    }

    fn add_seated(&mut self, mut entity: Entity, jockey: Option<Jockey>) {
        let seated = seat(&mut *self.entities, &mut entity, jockey);
        for mount in seated.before {
            self.add(mount);
        }
        self.add(entity);
        if let Some(rider) = seated.after {
            self.add(rider);
        }
    }

    fn room_for(&self, kind: usize, block: [i32; 3]) -> bool {
        let area = spawn_box(kind, [f64::from(block[0]) + 0.5, f64::from(block[1]), f64::from(block[2]) + 0.5]);
        no_collision_among(self.level, self.entities, area)
    }

    fn circumstances(&mut self, entity: &Entity) -> (Circumstances<'_>, &mut LevelRandom, &Entities) {
        let block = entity.body.position.map(|value| value.floor() as i32);
        let hazard = Hazard { difficulty: self.difficulty, effective: self.level.effective_difficulty(self.difficulty, self.clocks, block) };
        let camel_husk_room = entity.definition().name == HUSK && calcite_data::entity_type_id(CAMEL_HUSK).is_some_and(|kind| self.room_for(kind, block));
        let biome = self.level.biome_id(block);
        let (mut spot, random) = Spot::at(self.level, block);
        spot.camel_husk_room = camel_husk_room;
        (Circumstances { biome, reason: SpawnReason::Natural, hazard, spot }, random, &*self.entities)
    }
}

impl Obstacles for Spawning<'_> {
    type View = Level;

    fn view(&self) -> &Level {
        self.level
    }

    fn unobstructed(&self, area: &Aabb) -> bool {
        unobstructed_among(self.entities, self.players.all(), area)
    }

    fn no_collision_for(&self, entity: &Entity, area: Aabb) -> bool {
        no_collision_in_for(self.level, area, &entity.collision_context())
    }

    fn can_stand_on(&self, entity: &Entity, block: [i32; 3]) -> bool {
        entity_can_stand_on(self.level.block(block), &*self.level, block, &entity.collision_context())
    }
}

pub fn no_collision_among(level: &Level, entities: &Entities, area: Aabb) -> bool {
    no_hard_collision(entities, &area, None) && no_collision_in(level, area, Fluids::Pass)
}

pub fn unobstructed_among(entities: &Entities, players: &[SpawnPlayer], area: &Aabb) -> bool {
    let entities = entities.search(area).into_iter().filter_map(|id| entities.get(id)).filter(|other| other.blocks_building()).map(Entity::bounding_box);
    let players = players.iter().filter(|player| !player.spectator).map(|player| player.area);
    entities.chain(players).all(|blocker: Aabb| !blocker.intersects(area))
}

pub trait Budget {
    fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool;
    fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]);
}

impl Budget for SpawnState {
    fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool {
        SpawnState::can_spawn(self, level, kind, block)
    }

    fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]) {
        SpawnState::after_spawn(self, level, players, kind, block);
    }
}

pub(super) fn spawn_box(kind: usize, [x, y, z]: [f64; 3]) -> Aabb {
    let definition = &entity_types()[kind];
    let scale = spawn_type(kind).scale;
    Dimensions { width: scale * definition.width, height: scale * definition.height, eye_height: 0.0 }.area([x, y, z])
}

fn despawn_distance_sqr(kind: usize) -> Option<f64> {
    let category = mob_category(entity_types()[kind].category)?;
    let distance = f64::from(mob_categories()[category].despawn_distance);
    Some(distance * distance)
}

fn max_cluster_size(kind: &MobKind) -> i32 {
    match kind {
        MobKind::Fauna(fauna) => fauna.max_cluster_size(),
        MobKind::Nether(nether) => nether.max_cluster_size(),
        MobKind::Aquatic(crate::game::entities::mob::Aquatic::Fish(fish)) => Some(fish.max_school_size()),
        MobKind::Equine(_) => Some(EQUINE_MAX_CLUSTER_SIZE),
        MobKind::HappyGhast(_) => Some(HAPPY_GHAST_MAX_CLUSTER_SIZE),
        MobKind::Raider(raider) => raider.max_cluster_size(),
        _ => None,
    }
    .unwrap_or(tuning().natural.max_cluster_size)
}

fn max_group_size_reached(kind: &MobKind, _size: i32) -> bool {
    matches!(kind, MobKind::Aquatic(crate::game::entities::mob::Aquatic::Fish(fish)) if !fish.school)
}

impl Spawning<'_> {
    pub fn spawn_for_chunk(&mut self, state: &mut SpawnState, chunk: ChunkPos, categories: &[usize]) {
        for &category in categories {
            if state.can_spawn_local(self.players, category, chunk) {
                self.spawn_category_for_chunk(state, category, chunk);
            }
        }
    }

    pub fn spawn_category_for_chunk(&mut self, budget: &mut dyn Budget, category: usize, chunk: ChunkPos) {
        let start = self.random_pos_within(chunk);
        if start[1] > self.level.min_y() {
            self.spawn_category_for_position(budget, category, chunk, start);
        }
    }

    fn random_pos_within(&mut self, (chunk_x, chunk_z): ChunkPos) -> [i32; 3] {
        let level = &mut *self.level;
        let x = (chunk_x << 4) + level.random.next_int_bounded(16);
        let z = (chunk_z << 4) + level.random.next_int_bounded(16);
        let top = level.height(HeightmapKind::WorldSurface, x, z);
        let min_y = level.min_y();
        let y = level.random.next_int_between_inclusive(min_y, top);
        [x, y, z]
    }

    fn nearest_player_distance_sqr(&self, position: [f64; 3]) -> Option<f64> {
        let mut best: Option<f64> = None;
        for player in self.players.all().iter().filter(|player| !player.spectator) {
            let [dx, dy, dz] = [player.position[0] - position[0], player.position[1] - position[1], player.position[2] - position[2]];
            let distance = dx * dx + dy * dy + dz * dz;
            if best.is_none_or(|nearest| distance < nearest) {
                best = Some(distance);
            }
        }
        best
    }

    fn right_distance(&self, chunk: ChunkPos, [x, y, z]: [i32; 3], player_distance_sqr: f64) -> bool {
        let natural = &tuning().natural;
        if player_distance_sqr <= natural.min_player_distance_sqr {
            return false;
        }
        if let Some([spawn_x, spawn_y, spawn_z]) = self.respawn {
            let center = [f64::from(spawn_x) + 0.5, f64::from(spawn_y) + 0.5, f64::from(spawn_z) + 0.5];
            let [dx, dy, dz] = [center[0] - (f64::from(x) + 0.5), center[1] - f64::from(y), center[2] - (f64::from(z) + 0.5)];
            if dx * dx + dy * dy + dz * dz < natural.min_spawn_point_distance * natural.min_spawn_point_distance {
                return false;
            }
        }
        let here = (x >> 4, z >> 4);
        here == chunk || self.can_spawn_entities_in(here)
    }

    pub fn can_spawn_entities_in(&self, (x, z): ChunkPos) -> bool {
        let level = &*self.level;
        let (min_x, min_z) = (f64::from(x << 4), f64::from(z << 4));
        level.chunk_map.can_position_tick((x, z))
            && within_bounds(&level.border, min_x, min_z)
            && within_bounds(&level.border, min_x + 15.0, min_z + 15.0)
    }

    fn valid_for_type(&mut self, category: usize, spawner: &Spawner, (pos, picked_here): ([i32; 3], bool), player_distance_sqr: f64) -> bool {
        let kind = usize::from(spawner.entity_type);
        let definition = &entity_types()[kind];
        if definition.category == MISC {
            return false;
        }
        if !spawn_type(kind).far_from_player && despawn_distance_sqr(kind).is_some_and(|limit| player_distance_sqr > limit) {
            return false;
        }
        let level = &mut *self.level;
        if !definition.summon || !(picked_here || can_spawn_at(level, category, spawner, pos)) || !is_spawn_position_ok(level, kind, pos) {
            return false;
        }
        let mut context = RuleContext { level, players: self.players.all(), peaceful: self.difficulty == PEACEFUL, reason: SpawnReason::Natural };
        if check_spawn_rules(&mut context, kind, pos) != Some(true) {
            return false;
        }
        self.room_for(kind, pos)
    }

    fn valid_for_mob(&self, entity: &Entity, player_distance_sqr: f64) -> bool {
        let Behavior::Mob(mob) = &entity.behavior else {
            return false;
        };
        if despawn_distance_sqr(entity.kind).is_some_and(|limit| player_distance_sqr > limit) && remove_when_far_away(&mob.kind, (&entity.data, entity.tick_count), player_distance_sqr) {
            return false;
        }
        let block = entity.body.position.map(|value| value.floor() as i32);
        walk_target(&mob.kind)(self.level, block) >= 0.0 && check_spawn_obstruction(entity, self)
    }

    pub fn spawn_category_for_position(&mut self, budget: &mut dyn Budget, category: usize, chunk: ChunkPos, start: [i32; 3]) {
        if self.level.conducts_redstone(start) {
            return;
        }
        let y = start[1];
        let mut cluster_size = 0;
        let spread = tuning().natural.pack_spread;
        for _ in 0..tuning().natural.packs {
            let [mut x, _, mut z] = start;
            let mut current: Option<Spawner> = None;
            let mut picked_at: Option<[i32; 3]> = None;
            let mut group: Option<SpawnGroup> = None;
            let mut max = (self.level.random.next_float() * 4.0).ceil() as i32;
            let mut group_size = 0;
            let mut attempt = 0;
            while attempt < max {
                attempt += 1;
                let random = &mut self.level.random;
                x += random.next_int_bounded(spread) - random.next_int_bounded(spread);
                z += random.next_int_bounded(spread) - random.next_int_bounded(spread);
                let pos = [x, y, z];
                let center = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
                let Some(distance) = self.nearest_player_distance_sqr(center) else {
                    continue;
                };
                if !self.right_distance(chunk, pos, distance) {
                    continue;
                }
                let spawner = match current {
                    Some(spawner) => spawner,
                    None => {
                        let Some(spawner) = random_spawn_at(self.level, category, pos) else {
                            break;
                        };
                        current = Some(spawner);
                        picked_at = Some(pos);
                        max = sample(spawner.count, &mut self.level.random);
                        spawner
                    }
                };
                let kind = usize::from(spawner.entity_type);
                if !self.valid_for_type(category, &spawner, (pos, picked_at == Some(pos)), distance) || !budget.can_spawn(self.level, kind, pos) {
                    continue;
                }
                let Some(mut entity) = create_entity(kind, next_id(self.ids)).filter(|entity| matches!(entity.behavior, Behavior::Mob(_))) else {
                    return;
                };
                let yaw = self.level.random.next_float() * FULL_TURN;
                entity.body.position = center;
                entity.body.rotation = [yaw, 0.0];
                if !self.valid_for_mob(&entity, distance) {
                    continue;
                }
                let ids = self.ids;
                let (spawn, random, store) = self.circumstances(&entity);
                let mut host = StoreHost { store, ids, jockey: None };
                finalize_spawn_in(&mut entity, &spawn, random, &mut group, &mut host);
                let jockey = host.jockey;
                if let Some(leader) = fish_of(&entity).and_then(|fish| fish.leader).and_then(|leader| self.entities.get_mut(leader)) {
                    add_follower(leader);
                }
                cluster_size += 1;
                group_size += 1;
                let Behavior::Mob(mob) = &entity.behavior else {
                    unreachable!("natural spawns are mobs");
                };
                let (cluster_limit, group_full) = (max_cluster_size(&mob.kind), max_group_size_reached(&mob.kind, group_size));
                let id = entity.id;
                self.add_seated(entity, jockey);
                let block = self.entities.get(id).map_or(pos, |entity| entity.body.block_position());
                budget.after_spawn(self.level, self.players, kind, block);
                if cluster_size >= cluster_limit {
                    return;
                }
                if group_full {
                    break;
                }
            }
        }
    }
}
