use calcite_data::game_rule_ids::{COMMAND_BLOCKS_WORK, FIRE_SPREAD_RADIUS_AROUND_PLAYER, MAX_COMMAND_SEQUENCE_LENGTH, SPAWNER_BLOCKS_WORK, SPAWN_MOBS, TNT_EXPLODES};

use super::Game;
use crate::world::CommandBlockRules;
use crate::world::block_entities::{BlockEntityRules, PlayerSpot};
use crate::world::fire::FireRules;
use crate::world::random_ticks::ChunkTickRules;

const OVERWORLD_INDEX: usize = 0;

impl Game {
    pub(super) fn update_command_rules(&mut self, level: usize) {
        let rules = &self.shared.world.rules;
        let enabled = rules.boolean(COMMAND_BLOCKS_WORK);
        let max_sequence = rules.int(MAX_COMMAND_SEQUENCE_LENGTH);
        self.shared.world.levels[level].command_blocks.rules = CommandBlockRules { enabled, max_sequence };
    }

    pub(super) fn update_block_entity_rules(&mut self, level: usize) {
        let spawner_blocks_work = self.shared.world.rules.boolean(SPAWNER_BLOCKS_WORK);
        let players = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && !player.is_spectator())
            .map(|(_, player)| PlayerSpot { uuid: player.profile.id, position: player.position(), alive: player.is_alive() })
            .collect();
        self.shared.world.levels[level].block_entity_rules = BlockEntityRules { spawner_blocks_work, players };
    }

    pub(super) fn update_fire_rules(&mut self, level: usize) {
        let difficulty = i32::from(self.shared.difficulty());
        let spread_radius = self.shared.world.rules.int(FIRE_SPREAD_RADIUS_AROUND_PLAYER);
        let tnt_explodes = self.shared.world.rules.boolean(TNT_EXPLODES);
        let players = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && !player.is_spectator())
            .map(|(_, player)| player.position())
            .collect();
        self.shared.world.levels[level].fire = FireRules { difficulty, spread_radius, players, tnt_explodes };
    }

    pub(super) fn tick_random_ticks(&mut self, level: usize) {
        let rules = ChunkTickRules::read(&self.shared.world.rules);
        self.profiler.push("tickSpawningChunks");
        self.tick_spawning(level);
        self.profiler.pop_push("tickTickingChunks");
        self.shared.world.levels[level].tick_random_chunks(&rules);
        if level == OVERWORLD_INDEX && self.shared.world.rules.boolean(SPAWN_MOBS) {
            self.profiler.pop_push("customSpawners");
            self.tick_custom_spawners(level);
        }
        self.profiler.pop();
        self.send_level_events(level);
    }
}
