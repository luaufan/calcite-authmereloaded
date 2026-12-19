use serde_json::json;

use super::super::{Game, translatable};
use crate::embedded::report;
use crate::log;
use crate::messages::ConnectionId;

impl Game {
    pub(in crate::game) fn publish_server(&mut self, allow_commands: bool, port: i32) -> bool {
        self.set_guest_command_access(allow_commands);
        self.publish(port)
    }

    fn publish(&mut self, port: i32) -> bool {
        let Some(host) = &mut self.shared.host else {
            return false;
        };
        if host.published || !host.lan.open(port, &host.motd) {
            return false;
        }
        log::info(&format!("Published LAN server on port {port}"));
        host.published_port = port;
        host.published = true;
        true
    }

    pub(in crate::game) fn unpublish_server(&mut self) -> bool {
        let Some(host) = &self.shared.host else {
            return false;
        };
        if !host.published {
            return false;
        }
        log::info(&format!("Unpublishing integrated server (was on port {})", host.published_port));
        host.lan.close_listener();
        let owner = host.owner.id;
        let guests: Vec<ConnectionId> = self.in_game().filter(|(_, player)| player.profile.id != owner).map(|(id, _)| id).collect();
        for id in guests {
            self.disconnect(id, translatable("multiplayer.disconnect.server_shutdown"));
        }
        self.teardown_published_state();
        true
    }

    pub(in crate::game) fn teardown_published_state(&mut self) {
        if let Some(host) = &mut self.shared.host {
            host.lan.stop_pinger();
            host.published_port = -1;
            host.published = false;
        }
    }

    pub(in crate::game) fn published_port(&self) -> i32 {
        self.shared.host.as_ref().map_or(-1, |host| host.published_port)
    }

    pub(in crate::game) fn available_port(&self) -> i32 {
        self.shared.host.as_ref().map_or(-1, |host| host.lan.available_port())
    }

    pub(super) fn publish_from_client(&mut self, port: i32) {
        let published = self.publish(port);
        report(&json!({"type": "publish", "success": published, "port": port}));
    }

    pub(super) fn unpublish_from_client(&mut self) {
        let unpublished = self.unpublish_server();
        report(&json!({"type": "unpublish", "success": unpublished}));
    }
}
