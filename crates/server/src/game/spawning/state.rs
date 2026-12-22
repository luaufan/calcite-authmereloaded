
use calcite_data::{entity_types, env_ids, mob_categories, mob_category};

use super::tuning::tuning;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::Level;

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

const GRID_SHIFT: i32 = 4;

pub struct NearPlayers {
    natural: crate::world::pos_hash::PosSet<ChunkPos>,
    order: Vec<ChunkPos>,
    players: Vec<SpawnPlayer>,
    grid: crate::world::pos_hash::PosMap<ChunkPos, Vec<usize>>,
    span: i32,
}

impl NearPlayers {
    pub fn new(level: &Level, players: &[SpawnPlayer]) -> NearPlayers {
        let order = level.chunk_map.spawn_candidates();
        NearPlayers::with(order.iter().copied().collect(), order, players.to_vec())
    }

    #[cfg(test)]
    pub fn only(players: Vec<SpawnPlayer>) -> NearPlayers {
        NearPlayers::with(Default::default(), Vec::new(), players)
    }

    fn with(natural: crate::world::pos_hash::PosSet<ChunkPos>, order: Vec<ChunkPos>, players: Vec<SpawnPlayer>) -> NearPlayers {
        let mut grid: crate::world::pos_hash::PosMap<ChunkPos, Vec<usize>> = Default::default();
        for (index, player) in players.iter().enumerate().filter(|(_, player)| !player.spectator) {
            let cell = [0, 2].map(|axis| (calcite_java::mth::floor(player.position[axis]) >> 4) >> GRID_SHIFT);
            grid.entry((cell[0], cell[1])).or_default().push(index);
        }
        let reach_chunks = (tuning().natural.spawn_block_distance_sqr.sqrt() / 16.0).ceil() as i32 + 1;
        let span = (reach_chunks >> GRID_SHIFT) + 1;
        NearPlayers { natural, order, players, grid, span }
    }

    fn nearby(&self, (x, z): ChunkPos) -> impl Iterator<Item = usize> + '_ {
        let (cell_x, cell_z) = (x >> GRID_SHIFT, z >> GRID_SHIFT);
        (cell_x - self.span..=cell_x + self.span)
            .flat_map(move |grid_x| (cell_z - self.span..=cell_z + self.span).map(move |grid_z| (grid_x, grid_z)))
            .filter_map(|cell| self.grid.get(&cell))
            .flatten()
            .copied()
    }

    pub fn all(&self) -> &[SpawnPlayer] {
        &self.players
    }

    pub fn chunk_count(&self) -> i32 {
        self.natural.len() as i32
    }

    pub fn candidates(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.order.iter().copied()
    }

    fn player_close(player: &SpawnPlayer, (x, z): ChunkPos) -> bool {
        if player.spectator {
            return false;
        }
        let dx = f64::from((x << 4) + 8) - player.position[0];
        let dz = f64::from((z << 4) + 8) - player.position[2];
        dx * dx + dz * dz < tuning().natural.spawn_block_distance_sqr
    }

    pub fn close_for_spawning(&self, players_nearby: Option<bool>, chunk: ChunkPos) -> bool {
        players_nearby.unwrap_or_else(|| self.any_close(chunk))
    }

    pub fn any_close(&self, chunk: ChunkPos) -> bool {
        self.nearby(chunk).any(|index| NearPlayers::player_close(&self.players[index], chunk))
    }

    fn add_close(&self, chunk: ChunkPos, close: &mut Vec<usize>) -> std::ops::Range<usize> {
        let start = close.len();
        if self.natural.contains(&chunk) {
            close.extend(self.nearby(chunk).filter(|&index| NearPlayers::player_close(&self.players[index], chunk)));
            close[start..].sort_unstable();
        }
        start..close.len()
    }
}

struct LocalCaps {
    near: crate::world::pos_hash::PosMap<ChunkPos, std::ops::Range<usize>>,
    close: Vec<usize>,
    counts: Vec<Option<Vec<i32>>>,
}

impl LocalCaps {
    fn add(&mut self, players: &NearPlayers, chunk: ChunkPos, category: usize) {
        let LocalCaps { near, close, counts } = self;
        let near = near.entry(chunk).or_insert_with(|| players.add_close(chunk, close)).clone();
        for &player in &close[near] {
            if counts.len() <= player {
                counts.resize(player + 1, None);
            }
            counts[player].get_or_insert_with(|| vec![0; mob_categories().len()])[category] += 1;
        }
    }

    fn can_spawn(&mut self, players: &NearPlayers, chunk: ChunkPos, category: usize) -> bool {
        let LocalCaps { near, close, counts } = self;
        let near = near.entry(chunk).or_insert_with(|| players.add_close(chunk, close)).clone();
        close[near].iter().any(|&player| counts.get(player).and_then(Option::as_ref).is_none_or(|counts| counts[category] < mob_categories()[category].max))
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
            caps: LocalCaps { near: Default::default(), close: Vec::new(), counts: Vec::new() },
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
                state.caps.add(players, chunk, entity.category);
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

    pub fn can_spawn_local(&mut self, players: &NearPlayers, category: usize, chunk: ChunkPos) -> bool {
        self.caps.can_spawn(players, chunk, category)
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
        self.caps.add(players, (block[0] >> 4, block[2] >> 4), category);
    }
}
