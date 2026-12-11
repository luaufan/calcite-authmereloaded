use calcite_data::BlockState;
use calcite_world::HeightmapKind;

use super::World;
use super::blocks::Pos;
use super::chunk_map::{KINDS, RULES, Readiness};

const NETHER_SEARCH_RADIUS: i32 = 16;
const OVERWORLD_SEARCH_RADIUS: i32 = 128;

impl World {
    pub(super) fn load_portal_search(&mut self, level: usize, center: Pos, to_nether: bool) {
        let radius = if to_nether { NETHER_SEARCH_RADIUS } else { OVERWORLD_SEARCH_RADIUS };
        let chunk_radius = radius.div_euclid(16);
        let (x, z) = (center[0] >> 4, center[2] >> 4);
        let unknown: Vec<(i32, i32)> = (x - chunk_radius..=x + chunk_radius)
            .flat_map(|chunk_x| (z - chunk_radius..=z + chunk_radius).map(move |chunk_z| (chunk_x, chunk_z)))
            .filter(|&(x, z)| !self.levels[level].poi.get_mut().chunk_valid(x, z))
            .collect();
        self.load_empty_now(level, &unknown);
    }

    fn load_empty_now(&mut self, level: usize, chunks: &[(i32, i32)]) {
        for &chunk in chunks {
            self.levels[level].chunk_map.add_ticket(chunk, KINDS.unknown, RULES.max_level);
        }
        self.update_chunk_maps();
        for &chunk in chunks {
            self.levels[level].chunk_map.read_stored(chunk);
        }
        while chunks.iter().any(|&chunk| !self.levels[level].chunk_map.is_read(chunk)) {
            self.block_on_chunk();
        }
    }

    pub fn height_loading(&mut self, level: usize, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        let chunk = (x >> 4, z >> 4);
        let target = &self.levels[level];
        if !target.chunk_map.has_chunk(chunk) {
            let min_y = target.min_y();
            return if target.is_in_world_bounds([x, min_y, z]) { min_y } else { target.height(kind, x, z) };
        }
        if !target.chunk_map.is_full(chunk) {
            self.load_full_now(level, &[chunk]);
        }
        self.levels[level].height(kind, x, z)
    }

    pub fn block_state_loading(&mut self, level: usize, pos: Pos) -> BlockState {
        let dimension = self.levels[level].dimension_type;
        let chunk = (pos[0] >> 4, pos[2] >> 4);
        if (dimension.min_y..dimension.min_y + dimension.height).contains(&pos[1]) && !self.levels[level].chunk_map.is_full(chunk) {
            self.load_full_now(level, &[chunk]);
        }
        self.block_state(level, pos)
    }

    pub(crate) fn load_full_now(&mut self, level: usize, chunks: &[(i32, i32)]) {
        for &chunk in chunks {
            self.levels[level].chunk_map.add_ticket(chunk, KINDS.unknown, RULES.levels.full);
        }
        while chunks.iter().any(|&chunk| self.levels[level].chunk_map.readiness(chunk) == Readiness::Waiting) {
            self.block_on_chunk();
        }
        self.levels[level].update_light();
    }
}
