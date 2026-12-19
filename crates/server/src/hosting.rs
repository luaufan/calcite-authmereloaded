use std::sync::Arc;
use std::time::Duration;

use crate::config::Config;
use crate::embedded::{Embedded, Lan, LoadingView};
use crate::game::{Host, owner_focus};
use crate::players::{Hosted, PlayerLists};
use crate::properties::ServerProperties;
use crate::world::World;

pub fn start(config: &Config, (embedded, port): (&Embedded, i32), world: &mut World) -> Result<Host, String> {
    let settings = &config.embedded;
    let lan = Arc::new(Lan::new(settings, config.network.listen_backlog)?);
    let interval = Duration::from_millis(settings.loading_report_millis);
    world.loading = Some(LoadingView::new(embedded.status_radius, interval, owner_focus(world)));
    Ok(Host::new(embedded, (settings, port), lan, &world.data.level_name))
}

pub fn players(config: &Config, properties: &ServerProperties, host: &Host, world: &World) -> PlayerLists {
    let mut players = PlayerLists::unloaded(properties.max_players);
    players.host(Hosted {
        owner: host.owner.id,
        owner_level: config.embedded.owner_level,
        guest_level: config.embedded.guest_command_level,
        allow_commands: world.data.allow_commands,
        guest_command_access: false,
    });
    players
}
