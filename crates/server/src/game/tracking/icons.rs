use super::signals::Lens;
use super::waypoints::Transmitter;
use crate::game::Game;
use crate::game::play::LocatorIcon;
use crate::messages::ConnectionId;

impl Game {
    pub(in crate::game) fn waypoint_transmitters(&self, level: usize) -> Vec<Transmitter> {
        self.sights[level].waypoints.transmitters().to_vec()
    }

    pub(in crate::game) fn change_locator_icon(&mut self, level: usize, id: ConnectionId, change: impl FnOnce(&mut LocatorIcon)) {
        self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.untrack_waypoint(lookout, Transmitter::Player(id)));
        let style = self.shared.settings.tracking.waypoint_style.clone();
        if let Some(player) = self.player_mut(id) {
            let mut icon = player.locator_icon(&style);
            change(&mut icon);
            player.set_locator_icon(&icon, &style);
        }
        self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, Transmitter::Player(id)));
    }

    pub(in crate::game) fn locator_bar_changed(&mut self, enabled: bool) {
        for level in 0..self.sights.len() {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| match enabled {
                true => waypoints.update_all_players(lookout),
                false => waypoints.break_all_connections(lookout),
            });
        }
    }
}
