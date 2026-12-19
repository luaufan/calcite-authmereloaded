use serde_json::json;

use super::super::Game;
use crate::embedded::report;

#[derive(PartialEq)]
pub(super) struct Reported {
    world_game_mode: u8,
    personal_game_mode: Option<u8>,
    allow_commands: bool,
    guest_command_access: bool,
    force_game_mode: bool,
    published: bool,
    port: i32,
}

impl Game {
    pub(in crate::game) fn report_host_state(&mut self) {
        let Some(host) = &self.shared.host else {
            return;
        };
        let owner = host.owner.id;
        let state = Reported {
            world_game_mode: self.shared.settings.default_game_mode,
            personal_game_mode: self.in_game().find(|(_, player)| player.profile.id == owner).map(|(_, player)| player.game_mode),
            allow_commands: self.shared.world.data.allow_commands,
            guest_command_access: host.guest_command_access,
            force_game_mode: host.force_game_mode,
            published: host.published,
            port: host.published_port,
        };
        if host.reported.as_ref() == Some(&state) {
            return;
        }
        report(&json!({
            "type": "state",
            "world_game_mode": state.world_game_mode,
            "personal_game_mode": state.personal_game_mode,
            "allow_commands": state.allow_commands,
            "guest_command_access": state.guest_command_access,
            "force_game_mode": state.force_game_mode,
            "published": state.published,
            "port": state.port,
        }));
        if let Some(host) = &mut self.shared.host {
            host.reported = Some(state);
        }
    }
}
