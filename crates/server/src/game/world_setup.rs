use calcite_data::game_rule_ids::{ADVANCE_TIME, ADVANCE_WEATHER, SPAWN_WANDERING_TRADERS, TNT_EXPLODES};
use calcite_world::RuleValue;

use super::Game;

const OVERWORLD_CLOCK: &str = "minecraft:overworld";
const NOON: &str = "minecraft:noon";
const SPECTATOR: u8 = 3;
const STILL_RULES: [usize; 4] = [ADVANCE_WEATHER, ADVANCE_TIME, SPAWN_WANDERING_TRADERS, TNT_EXPLODES];

impl Game {
    pub(super) fn prepare_world(&mut self) {
        let creating = !self.shared.world.data.initialized;
        let mut preparing = self.shared.world.start_preparing();
        while !self.shared.world.prepare_step(&mut preparing) {
            self.run_chunk_reports();
        }
        self.run_chunk_reports();
        self.add_all_worldgen_entities();
        let world = &mut self.shared.world;
        world.finish_preparing(preparing);
        let debug = world.is_debug;
        if creating && debug {
            self.setup_debug_level();
        }
        if debug {
            self.set_frozen(true);
        }
    }

    fn setup_debug_level(&mut self) {
        self.shared.world.data.difficulty_locked = true;
        for rule in STILL_RULES {
            self.set_game_rule(rule, RuleValue::Bool(false));
        }
        if let Some(clock) = self.shared.world.clocks.id_of(OVERWORLD_CLOCK) {
            self.move_to_time_marker(clock, NOON);
        }
        self.shared.settings.default_game_mode = SPECTATOR;
    }
}
