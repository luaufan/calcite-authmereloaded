use calcite_data::env_ids::MOON_PHASE;
use calcite_world::{Clocks, effective_difficulty_at, moon_brightness, overworld_clock_time};
use calcite_worldgen::template::Conditions;

use super::{Level, World};

#[derive(Clone, Copy, Default)]
pub struct WorldHazard {
    difficulty: u8,
    clock_time: i64,
}

impl WorldHazard {
    pub fn difficulty(self) -> u8 {
        self.difficulty
    }
}

impl Level {
    pub fn note_hazard(&self, difficulty: u8, clocks: &Clocks) {
        self.world_hazard.set(WorldHazard { difficulty, clock_time: overworld_clock_time(clocks) });
    }

    pub fn placing_conditions(&self) -> Conditions {
        let WorldHazard { difficulty, clock_time } = self.world_hazard.get();
        let moon_brightness = moon_brightness(self.dimension_attribute(MOON_PHASE).moon_phase());
        Conditions { difficulty, clock_time, moon_brightness, game_time: self.game_time(), spawning_monsters: self.spawning_monsters, dimension: calcite_worldgen::names::intern(&self.name) }
    }

    pub fn effective_difficulty(&self, difficulty: u8, clocks: &Clocks, pos: [i32; 3]) -> f32 {
        let inhabited = self.inhabited_time((pos[0] >> 4, pos[2] >> 4));
        let moon = self.block_attribute(calcite_data::env_ids::MOON_PHASE, pos).moon_phase();
        effective_difficulty_at(difficulty, clocks, moon, inhabited)
    }
}

impl World {
    pub fn effective_difficulty(&self, level: usize, pos: [i32; 3]) -> f32 {
        self.levels[level].effective_difficulty(self.difficulty, &self.clocks, pos)
    }
}
