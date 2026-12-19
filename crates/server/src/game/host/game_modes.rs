use super::super::Game;
use super::super::play::GAME_MASTER_LEVEL;
use crate::messages::ConnectionId;

impl Game {
    pub(in crate::game) fn update_game_mode_based_on_permission(&mut self) -> i32 {
        if !self.shared.host.as_ref().is_some_and(super::Host::force_game_mode) {
            return 0;
        }
        let mode = self.shared.settings.default_game_mode;
        let players: Vec<(ConnectionId, u128)> = self.in_game().map(|(id, player)| (id, player.profile.id)).collect();
        let mut count = 0;
        for (id, profile) in players {
            if self.shared.players.op_level(profile) < GAME_MASTER_LEVEL && self.set_game_mode(id, mode) {
                count += 1;
            }
        }
        count
    }

    pub(super) fn set_world_game_type(&mut self, mode: u8) {
        self.shared.settings.default_game_mode = mode;
        self.update_game_mode_based_on_permission();
    }

    pub(super) fn set_personal_game_type(&mut self, mode: u8) {
        let Some(owner) = self.shared.host.as_ref().map(|host| host.owner.id) else {
            return;
        };
        if let Some(id) = self.player_by_uuid(owner) {
            self.set_game_mode(id, mode);
        }
    }

    pub(super) fn set_world_allow_commands(&mut self, allowed: bool) {
        self.shared.world.data.allow_commands = allowed;
        self.sync_hosted_commands();
        self.update_game_mode_based_on_permission();
        self.update_permissions();
    }

    pub(in crate::game) fn set_guest_command_access(&mut self, allowed: bool) {
        if let Some(host) = &mut self.shared.host {
            host.guest_command_access = allowed;
        }
        self.sync_hosted_commands();
        self.update_permissions();
        self.update_game_mode_based_on_permission();
    }

    pub(super) fn set_force_game_mode(&mut self, forced: bool) {
        if let Some(host) = &mut self.shared.host {
            host.force_game_mode = forced;
        }
        self.update_game_mode_based_on_permission();
    }

    fn sync_hosted_commands(&mut self) {
        let guest_command_access = self.shared.host.as_ref().is_some_and(|host| host.guest_command_access);
        let allow_commands = self.shared.world.data.allow_commands;
        self.shared.players.set_hosted_commands(allow_commands, guest_command_access);
    }

    fn update_permissions(&self) {
        for (id, _) in self.in_game() {
            self.send_player_permission_level(id);
        }
    }
}
