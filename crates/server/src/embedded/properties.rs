use std::collections::BTreeMap;

use super::launch::{ClientOptions, EmbeddedSettings};
use crate::config::Rule;
use crate::properties::ServerProperties;

const BOUND_BY_SYSTEM: i32 = 0;

pub fn integrated_properties(rules: &BTreeMap<String, Rule>, settings: &EmbeddedSettings, options: &ClientOptions) -> Result<ServerProperties, String> {
    let mut properties = ServerProperties::defaults(rules)?;
    properties.online_mode = true;
    properties.server_ip = settings.bind_address.clone();
    properties.server_port = BOUND_BY_SYSTEM;
    properties.max_players = settings.max_players;
    properties.op_permission_level = settings.operator_level;
    properties.function_permission_level = settings.function_level;
    properties.view_distance = settings.starting_view_distance;
    properties.simulation_distance = settings.starting_simulation_distance;
    properties.sync_chunk_writes = options.sync_writes;
    properties.enforce_secure_profile = false;
    properties.allow_flight = true;
    properties.spawn_protection = 0;
    properties.pause_when_empty_seconds = 0;
    properties.rate_limit = 0;
    properties.chat_spam_threshold_seconds = 0;
    properties.command_spam_threshold_seconds = 0;
    properties.player_idle_timeout = 0;
    properties.max_tick_time = 0;
    properties.force_game_mode = false;
    properties.white_list = false;
    Ok(properties)
}
