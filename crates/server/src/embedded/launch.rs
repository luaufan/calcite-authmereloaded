use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use calcite_java::uuid::parse_uuid;
use calcite_protocol::Property;
use serde::Deserialize;

use crate::messages::{Profile, valid_player_name};

const MAX_LEVEL: u8 = 4;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct EmbeddedSettings {
    pub variable: String,
    pub line_prefix: String,
    pub bind_address: String,
    pub max_players: i32,
    pub operator_level: u8,
    pub function_level: u8,
    pub owner_level: u8,
    pub guest_command_level: u8,
    pub starting_view_distance: i32,
    pub starting_simulation_distance: i32,
    pub min_distance: i32,
    pub lan_group: String,
    pub lan_port: u16,
    pub lan_interval_millis: u64,
    pub fallback_port: i32,
    pub loading_report_millis: u64,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ClientOptions {
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub entity_distance_scaling: f64,
    pub sync_writes: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    owner: Owner,
    client_jar: PathBuf,
    options: ClientOptions,
    status_radius: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    name: String,
    id: String,
    properties: Vec<OwnerProperty>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerProperty {
    name: String,
    value: String,
    signature: Option<String>,
}

impl EmbeddedSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.variable.is_empty() || self.line_prefix.is_empty() {
            return Err("embedded variable and line-prefix must not be empty".to_owned());
        }
        self.bind_address.parse::<IpAddr>().map_err(|error| format!("embedded bind-address {}: {error}", self.bind_address))?;
        self.lan_group.parse::<Ipv4Addr>().map_err(|error| format!("embedded lan-group {}: {error}", self.lan_group))?;
        if [self.operator_level, self.function_level, self.owner_level, self.guest_command_level].iter().any(|&level| level > MAX_LEVEL) {
            return Err(format!("embedded permission levels must be at most {MAX_LEVEL}"));
        }
        if self.max_players <= 0 || self.min_distance < 0 || self.starting_view_distance < 0 || self.starting_simulation_distance < 0 {
            return Err("embedded max-players must be above 0 and distances not negative".to_owned());
        }
        if self.lan_interval_millis == 0 || self.loading_report_millis == 0 {
            return Err("embedded lan-interval-millis and loading-report-millis must be above 0".to_owned());
        }
        Ok(())
    }
}

impl ClientOptions {
    pub fn validate(&self) -> Result<(), String> {
        if self.view_distance < 0 || self.simulation_distance < 0 || !self.entity_distance_scaling.is_finite() || self.entity_distance_scaling < 0.0 {
            return Err("options need distances and an entity distance scaling that are not negative".to_owned());
        }
        Ok(())
    }
}

pub struct Embedded {
    pub owner: Profile,
    pub client_jar: PathBuf,
    pub options: ClientOptions,
    pub status_radius: i32,
}

impl Embedded {
    pub fn from_environment(settings: &EmbeddedSettings) -> Result<Option<Embedded>, String> {
        let Some(value) = std::env::var_os(&settings.variable) else {
            return Ok(None);
        };
        let variable = &settings.variable;
        let value = value.into_string().map_err(|_| format!("{variable} is not Unicode"))?;
        let text = if value.trim_start().starts_with('{') {
            value
        } else {
            fs::read_to_string(&value).map_err(|error| format!("{variable} names {value}: {error}"))?
        };
        let launch: Launch = serde_json::from_str(&text).map_err(|error| format!("{variable}: {error}"))?;
        if !valid_player_name(&launch.owner.name) {
            return Err(format!("{variable}: invalid owner name {:?}", launch.owner.name));
        }
        let id = parse_uuid(&launch.owner.id).map_err(|error| format!("{variable}: owner id: {error}"))?;
        launch.options.validate().map_err(|error| format!("{variable}: {error}"))?;
        if launch.status_radius < 0 {
            return Err(format!("{variable}: negative status_radius"));
        }
        let properties = launch
            .owner
            .properties
            .into_iter()
            .map(|property| Property { name: property.name, value: property.value, signature: property.signature })
            .collect();
        Ok(Some(Embedded {
            owner: Profile { id, name: launch.owner.name, properties },
            client_jar: launch.client_jar,
            options: launch.options,
            status_radius: launch.status_radius,
        }))
    }
}
