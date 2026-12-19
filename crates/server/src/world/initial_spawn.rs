use calcite_world::{HeightmapKind, Spawn};

use super::chunk_map::ChunkStatus;
use crate::embedded::Stage;
use super::load_progress::LoadProgress;
use super::spawn::respawn_height;
use super::World;

const OVERWORLD: usize = 0;
const DEBUG_SPAWN: (i32, i32, i32) = (0, 80, 0);
const SPIRAL_SIDE: i32 = 11;
const SPIRAL_RADIUS: i32 = 5;
const CHUNK_CENTER: i32 = 8;
const DEFAULT_HEIGHT: i32 = 64;

impl World {
    pub fn set_initial_spawn(&mut self, progress: &mut LoadProgress) {
        if self.is_debug {
            self.set_spawn(DEBUG_SPAWN);
            return;
        }
        let (origin, height) = match self.levels[OVERWORLD].generator.worldgen() {
            Some(worldgen) => (worldgen.spawn_origin(), worldgen.spawn_height()),
            None => ((0, 0), DEFAULT_HEIGHT),
        };
        progress.start_global_spawn();
        self.report_load_start(Stage::PrepareGlobalSpawn, 0);
        self.report_load_focus(OVERWORLD, origin);
        let height = if height < self.levels[OVERWORLD].min_y() { self.surface_at_center(origin) } else { height };
        self.set_spawn((origin.0 * 16 + CHUNK_CENTER, height, origin.1 * 16 + CHUNK_CENTER));
        if let Some(found) = self.search_spawn_spiral(origin) {
            self.set_spawn(found);
        }
        if self.bonus_chest {
            let spawn = &self.data.spawn;
            let position = [spawn.x, spawn.y, spawn.z];
            self.levels[OVERWORLD].place_bonus_chest(position);
        }
        self.report_load_finish(Stage::PrepareGlobalSpawn);
    }

    fn set_spawn(&mut self, (x, y, z): (i32, i32, i32)) {
        let dimension = self.levels[OVERWORLD].name.clone();
        self.data.spawn = Spawn { dimension, x, y, z, yaw: 0.0, pitch: 0.0 };
    }

    fn surface_at_center(&mut self, (chunk_x, chunk_z): (i32, i32)) -> i32 {
        let level = &mut self.levels[OVERWORLD];
        level.load_now((chunk_x, chunk_z), ChunkStatus::Full);
        level.height(HeightmapKind::WorldSurface, chunk_x * 16 + CHUNK_CENTER, chunk_z * 16 + CHUNK_CENTER)
    }

    fn search_spawn_spiral(&mut self, (origin_x, origin_z): (i32, i32)) -> Option<(i32, i32, i32)> {
        let (mut x, mut z, mut dx, mut dz) = (0, 0, 0, -1);
        for _ in 0..SPIRAL_SIDE * SPIRAL_SIDE {
            if (-SPIRAL_RADIUS..=SPIRAL_RADIUS).contains(&x) && (-SPIRAL_RADIUS..=SPIRAL_RADIUS).contains(&z)
                && let Some(found) = self.spawn_in_chunk((origin_x + x, origin_z + z))
            {
                return Some(found);
            }
            if x == z || (x < 0 && x == -z) || (x > 0 && x == 1 - z) {
                (dx, dz) = (-dz, dx);
            }
            x += dx;
            z += dz;
        }
        None
    }

    fn spawn_in_chunk(&mut self, (chunk_x, chunk_z): (i32, i32)) -> Option<(i32, i32, i32)> {
        self.levels[OVERWORLD].load_now((chunk_x, chunk_z), ChunkStatus::Full);
        for x in chunk_x * 16..chunk_x * 16 + 16 {
            for z in chunk_z * 16..chunk_z * 16 + 16 {
                if let Some(y) = respawn_height(self, OVERWORLD, x, z) {
                    return Some((x, y, z));
                }
            }
        }
        None
    }
}
