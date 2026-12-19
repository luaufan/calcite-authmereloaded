mod control;
mod focus;
mod lifetime;
mod game_modes;
mod options;
mod pausing;
mod publishing;
mod state;

use std::sync::Arc;

pub use focus::owner_focus;

use crate::embedded::{ClientOptions, Embedded, EmbeddedSettings, Lan};
use crate::messages::Profile;

pub struct Host {
    pub owner: Profile,
    settings: EmbeddedSettings,
    port: i32,
    lan: Arc<Lan>,
    paused: bool,
    client_paused: bool,
    options: ClientOptions,
    previous_simulation_distance: i32,
    published_port: i32,
    published: bool,
    guest_command_access: bool,
    force_game_mode: bool,
    motd: String,
    reported: Option<state::Reported>,
}

impl Host {
    pub fn new(embedded: &Embedded, (settings, port): (&EmbeddedSettings, i32), lan: Arc<Lan>, level_name: &str) -> Host {
        Host {
            owner: embedded.owner.clone(),
            settings: settings.clone(),
            port,
            lan,
            paused: true,
            client_paused: false,
            options: embedded.options,
            previous_simulation_distance: 0,
            published_port: -1,
            published: false,
            guest_command_access: false,
            force_game_mode: true,
            motd: format!("{} - {level_name}", embedded.owner.name),
            reported: None,
        }
    }

    pub fn lan(&self) -> Arc<Lan> {
        Arc::clone(&self.lan)
    }

    pub fn motd(&self) -> &str {
        &self.motd
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn published(&self) -> bool {
        self.published
    }

    pub fn force_game_mode(&self) -> bool {
        self.force_game_mode
    }

    pub fn tracking_distance(&self, range: i32) -> i32 {
        (self.options.entity_distance_scaling * f64::from(range)) as i32
    }
}
