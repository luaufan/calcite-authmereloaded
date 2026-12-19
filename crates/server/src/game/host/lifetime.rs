use serde_json::json;

use super::super::Game;
use crate::embedded::report;

impl Game {
    pub(in crate::game) fn report_ready(&self) {
        if let Some(host) = &self.shared.host {
            report(&json!({"type": "ready", "port": host.port}));
        }
    }
}
