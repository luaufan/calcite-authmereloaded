
use calcite_data::{entity_types, env_ids, mob_categories, mob_category};

use super::tuning::tuning;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::pos_hash::PosMap;

pub type ChunkPos = (i32, i32);

#[derive(Clone, Copy)]
pub struct SpawnPlayer {
    pub connection: Option<ConnectionId>,
    pub position: [f64; 3],
    pub area: Aabb,
    pub spectator: bool,
    pub creative: bool,
    pub alive: bool,
}

const ZONE_SHIFT: i32 = 3;

struct Near {
    x: f64,
    z: f64,
    player: usize,
}

pub struct NearPlayers {
    order: Vec<ChunkPos>,
    players: Vec<SpawnPlayer>,
    zones: PosMap<ChunkPos, Vec<Near>>,
}

impl NearPlayers {
    pub fn new(level: &Level, players: &[SpawnPlayer]) -> NearPlayers {
        NearPlayers::with(level.chunk_map.spawn_candidates(), players.to_vec())
    }

    #[cfg(test)]
    pub fn only(players: Vec<SpawnPlayer>) -> NearPlayers {
        NearPlayers::with(Vec::new(), players)
    }

    fn with(order: Vec<ChunkPos>, players: Vec<SpawnPlayer>) -> NearPlayers {
        let reach_chunks = (tuning().natural.spawn_block_distance_sqr.sqrt() / 16.0).ceil() as i32;
        let span = (reach_chunks + (1 << ZONE_SHIFT) - 1) >> ZONE_SHIFT;
        let mut zones: PosMap<ChunkPos, Vec<Near>> = PosMap::default();
        for (index, player) in players.iter().enumerate().filter(|(_, player)| !player.spectator) {
            let [x, _, z] = player.position;
            let [zone_x, zone_z] = [x, z].map(|axis| (calcite_java::mth::floor(axis) >> 4) >> ZONE_SHIFT);
            for near_x in zone_x - span..=zone_x + span {
                for near_z in zone_z - span..=zone_z + span {
                    zones.entry((near_x, near_z)).or_default().push(Near { x, z, player: index });
                }
            }
        }
        NearPlayers { order, players, zones }
    }

    fn close(&self, (x, z): ChunkPos) -> impl Iterator<Item = usize> + '_ {
        let limit = tuning().natural.spawn_block_distance_sqr;
        let [center_x, center_z] = [x, z].map(|axis| f64::from((axis << 4) + 8));
        self.zones.get(&(x >> ZONE_SHIFT, z >> ZONE_SHIFT)).into_iter().flatten().filter_map(move |near| {
            let (dx, dz) = (center_x - near.x, center_z - near.z);
            (dx * dx + dz * dz < limit).then_some(near.player)
        })
    }

    pub fn all(&self) -> &[SpawnPlayer] {
        &self.players
    }

    pub fn chunk_count(&self) -> i32 {
        self.order.len() as i32
    }

    pub fn candidates(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.order.iter().copied()
    }

    pub fn close_for_spawning(&self, players_nearby: Option<bool>, chunk: ChunkPos) -> bool {
        players_nearby.unwrap_or_else(|| self.any_close(chunk))
    }

    pub fn any_close(&self, chunk: ChunkPos) -> bool {
        self.close(chunk).next().is_some()
    }
}

struct LocalCaps {
    categories: usize,
    counts: Vec<i32>,
}

impl LocalCaps {
    fn new(players: &NearPlayers) -> LocalCaps {
        let categories = mob_categories().len();
        LocalCaps { categories, counts: vec![0; players.all().len() * categories] }
    }

    fn add(&mut self, level: &Level, players: &NearPlayers, chunk: ChunkPos, category: usize) {
        if !level.chunk_map.is_spawn_candidate(chunk) {
            return;
        }
        for player in players.close(chunk) {
            self.counts[player * self.categories + category] += 1;
        }
    }

    fn can_spawn(&self, players: &NearPlayers, candidate: ChunkPos, category: usize) -> bool {
        let max = mob_categories()[category].max;
        players.close(candidate).any(|player| self.counts[player * self.categories + category] < max)
    }
}

pub struct SpawnState {
    chunk_count: i32,
    counts: Vec<i32>,
    charges: Vec<([i32; 3], f64)>,
    caps: LocalCaps,
    last_checked: Option<([i32; 3], usize)>,
    last_charge: f64,
}

pub struct Counted {
    pub kind: usize,
    pub category: usize,
    pub block: [i32; 3],
    pub mob: bool,
}

pub fn spawn_charge(level: &Level, kind: usize, block: [i32; 3]) -> Option<(f64, f64)> {
    if !level.environment.may_cost_spawn(kind) {
        return None;
    }
    let spawns = level.block_attribute(env_ids::NATURAL_MOB_SPAWNS, block);
    let cost = spawns.spawns().cost(kind as u16)?;
    Some((cost.charge, cost.energy_budget))
}

impl SpawnState {
    pub fn new(level: &Level, players: &NearPlayers, counted: impl Iterator<Item = Counted>) -> SpawnState {
        let mut state = SpawnState {
            chunk_count: players.chunk_count(),
            counts: vec![0; mob_categories().len()],
            charges: Vec::new(),
            caps: LocalCaps::new(players),
            last_checked: None,
            last_charge: 0.0,
        };
        for entity in counted {
            let chunk = (entity.block[0] >> 4, entity.block[2] >> 4);
            if !level.chunk_map.is_full(chunk) || level.loaded_chunk(chunk.0, chunk.1).is_none() {
                continue;
            }
            if let Some((charge, _)) = spawn_charge(level, entity.kind, entity.block) {
                state.add_charge(entity.block, charge);
            }
            if entity.mob {
                state.caps.add(level, players, chunk, entity.category);
            }
            state.counts[entity.category] += 1;
        }
        state
    }

    fn add_charge(&mut self, block: [i32; 3], charge: f64) {
        if charge != 0.0 {
            self.charges.push((block, charge));
        }
    }

    fn energy_change(&self, [x, y, z]: [i32; 3], charge: f64) -> f64 {
        if charge == 0.0 {
            return 0.0;
        }
        let mut change = 0.0;
        for &([px, py, pz], point) in &self.charges {
            let [dx, dy, dz] = [f64::from(px - x), f64::from(py - y), f64::from(pz - z)];
            let distance = dx * dx + dy * dy + dz * dz;
            change += if distance == 0.0 { f64::INFINITY } else { point / distance.sqrt() };
        }
        change * charge
    }

    pub fn can_spawn_global(&self, category: usize) -> bool {
        let max = mob_categories()[category].max * self.chunk_count / tuning().natural.cap_chunk_area;
        self.counts[category] < max
    }

    pub fn can_spawn_local(&self, players: &NearPlayers, category: usize, candidate: ChunkPos) -> bool {
        self.caps.can_spawn(players, candidate, category)
    }

    pub fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool {
        self.last_checked = Some((block, kind));
        let Some((charge, budget)) = spawn_charge(level, kind, block) else {
            self.last_charge = 0.0;
            return true;
        };
        self.last_charge = charge;
        self.energy_change(block, charge) <= budget
    }

    pub fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]) {
        let category = mob_category(entity_types()[kind].category).expect("every entity type has a category");
        let charge = if self.last_checked == Some((block, kind)) {
            self.last_charge
        } else {
            spawn_charge(level, kind, block).map_or(0.0, |(charge, _)| charge)
        };
        self.add_charge(block, charge);
        self.counts[category] += 1;
        self.caps.add(level, players, (block[0] >> 4, block[2] >> 4), category);
    }
}
