use crate::log;

use super::super::Game;

impl Game {
    pub(super) fn follow_client_distances(&mut self) {
        let Some(host) = &self.shared.host else {
            return;
        };
        let minimum = host.settings.min_distance;
        let view_distance = host.options.view_distance.max(minimum);
        let simulation_distance = host.options.simulation_distance.max(minimum);
        let previous_simulation_distance = host.previous_simulation_distance;
        let current_view_distance = self.shared.properties.view_distance;
        if view_distance != current_view_distance {
            log::info(&format!("Changing view distance to {view_distance}, from {current_view_distance}"));
            self.shared.properties.view_distance = view_distance;
            self.set_view_distance(view_distance);
        }
        if simulation_distance != previous_simulation_distance {
            log::info(&format!("Changing simulation distance to {simulation_distance}, from {previous_simulation_distance}"));
            self.shared.properties.simulation_distance = simulation_distance;
            self.set_simulation_distance(simulation_distance);
            if let Some(host) = &mut self.shared.host {
                host.previous_simulation_distance = simulation_distance;
            }
        }
    }
}
