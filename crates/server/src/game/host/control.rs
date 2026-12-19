use crate::embedded::Control;

use super::super::Game;

impl Game {
    pub(in crate::game) fn control(&mut self, control: Control) {
        let Some(host) = self.shared.host.as_mut() else {
            return;
        };
        match control {
            Control::Pause(paused) => host.client_paused = paused,
            Control::Options(options) => {
                host.options = options;
                calcite_world::configure_sync_writes(options.sync_writes);
            }
            Control::Publish(port) => self.publish_from_client(port),
            Control::Unpublish => self.unpublish_from_client(),
            Control::WorldGameMode(mode) => self.set_world_game_type(mode),
            Control::PersonalGameMode(mode) => self.set_personal_game_type(mode),
            Control::AllowCommands(allowed) => self.set_world_allow_commands(allowed),
            Control::GuestCommandAccess(allowed) => self.set_guest_command_access(allowed),
            Control::ForceGameMode(forced) => self.set_force_game_mode(forced),
        }
        self.report_host_state();
    }
}
