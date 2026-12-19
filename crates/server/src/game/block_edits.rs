use calcite_protocol::play::{JigsawEdit, JigsawGenerate};
use calcite_structures::definition::pool_names;
use calcite_worldgen::names::{find, intern};

use super::Game;
use super::entities::Arrivals;
use crate::log;
use crate::messages::ConnectionId;
use crate::world::block_entities::{Jigsaw, joint_named};
use crate::world::blocks::Pos;
use crate::world::structure_commands::JigsawRequest;

const TEST_MODES: [&str; 4] = ["start", "log", "fail", "accept"];
const GENERATE_PACKET: &str = "net.minecraft.network.protocol.game.ServerboundJigsawGeneratePacket@0";

impl Game {
    fn game_master_level(&self, id: ConnectionId) -> Option<usize> {
        self.player(id).filter(|player| player.can_use_game_master_blocks(&self.shared)).map(|player| player.level_index())
    }

    pub(super) fn edit_jigsaw(&mut self, id: ConnectionId, edit: JigsawEdit) {
        let Some(level) = self.game_master_level(id) else {
            return;
        };
        let jigsaw = Jigsaw {
            name: edit.name,
            target: edit.target,
            pool: edit.pool,
            final_state: edit.final_state,
            joint: joint_named(&edit.joint),
            placement_priority: edit.placement_priority,
            selection_priority: edit.selection_priority,
        };
        self.shared.world.levels[level].edit_jigsaw(edit.pos, jigsaw);
        self.send_level_events(level);
    }

    pub(super) fn generate_jigsaw(&mut self, id: ConnectionId, generate: JigsawGenerate) {
        let Some(level) = self.game_master_level(id) else {
            return;
        };
        let Some(start) = self.shared.world.levels[level].jigsaw_start(generate.pos) else {
            return;
        };
        let Some(pool) = find(&start.pool).filter(|pool| pool_names().contains(pool)) else {
            log::error(&format!("Unable to generate jigsaw with missing target pool {}", start.pool));
            return;
        };
        if !self.shared.world.levels[level].has_worldgen() {
            return;
        }
        let request = JigsawRequest { pool, target: intern(&start.target), max_depth: generate.levels, position: start.position, keep_jigsaws: generate.keep_jigsaws };
        let difficulty = self.shared.difficulty();
        let (world, ids, profiles) = self.shared.world_and_arrivals();
        let arrivals = Arrivals::into(&mut self.entities[level], ids, profiles, difficulty);
        let placed = world.levels[level].place_jigsaw(&request, &arrivals);
        let joined = arrivals.joined();
        self.admit_placed(level, joined);
        self.add_worldgen_entities(level);
        self.send_level_events(level);
        if let Ok(Err(thrown)) = placed {
            self.fail_generate(id, &format!("{}: {}", thrown.class, thrown.message));
        }
    }

    fn fail_generate(&mut self, id: ConnectionId, exception: &str) {
        if let Some(player) = self.player_mut(id) {
            player.fail_packet(GENERATE_PACKET, exception);
        }
    }

    pub(super) fn edit_test_block(&mut self, id: ConnectionId, pos: Pos, mode: u8, message: String) {
        let Some(level) = self.game_master_level(id) else {
            return;
        };
        let mode = TEST_MODES.get(usize::from(mode)).copied().unwrap_or(TEST_MODES[0]);
        self.shared.world.levels[level].edit_test_block(pos, mode, message);
        self.send_level_events(level);
    }
}
