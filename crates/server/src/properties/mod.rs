use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::Rule;
use crate::log::{self, MAIN_THREAD};
use crate::server_pack::{PackSettings, ServerPack, server_pack};

use calcite_java::date;
use calcite_java::properties as java_properties;

mod mutable;
mod read;

use read::{Reader, normalize};

const LEGACY_PACK_HASH: &str = "resource-pack-hash";
const LEGACY_ANNOUNCE_ACHIEVEMENTS: &str = "announce-player-achievements";
const MALFORMED_ESCAPE: &str = "java.lang.IllegalArgumentException: Malformed \\uxxxx encoding.";

#[derive(Clone)]
pub struct ServerProperties {
    pub online_mode: bool,
    pub server_ip: String,
    pub server_port: i32,
    pub motd: String,
    pub max_players: i32,
    pub auth_enabled: bool,
    pub auth_database: String,
    pub auth_hash: AuthHash,
    pub auth_session_seconds: i32,
    pub auth_max_login_attempts: i32,
    pub skin_enabled: bool,
    pub skin_database: String,
    pub enable_status: bool,
    pub enforce_secure_profile: bool,
    pub accepts_transfers: bool,
    pub level_name: String,
    pub network_compression_threshold: i32,
    pub region_file_compression: String,
    pub white_list: bool,
    pub enforce_whitelist: bool,
    pub op_permission_level: u8,
    pub function_permission_level: u8,
    pub difficulty: u8,
    pub game_mode: u8,
    pub force_game_mode: bool,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub allow_flight: bool,
    pub player_idle_timeout: i32,
    pub log_ips: bool,
    pub prevent_proxy_connections: bool,
    pub broadcast_console_to_ops: bool,
    pub chat_spam_threshold_seconds: i32,
    pub command_spam_threshold_seconds: i32,
    pub max_chained_neighbor_updates: i32,
    pub entity_broadcast_range_percentage: i32,
    pub spawn_protection: i32,
    pub level_seed: String,
    pub level_type: String,
    pub generator_settings: String,
    pub generate_structures: bool,
    pub hardcore: bool,
    pub initial_enabled_packs: String,
    pub initial_disabled_packs: String,
    pub pause_when_empty_seconds: i32,
    pub key_rotation_period_seconds: i32,
    pub allowed_connection_ids: String,
    pub enable_legacy_status: bool,
    pub status_contact_details: String,
    pub max_world_size: i32,
    pub hide_online_players: bool,
    pub server_pack: Option<ServerPack>,
    pack_settings: PackSettings,
    pub announce_player_achievements: Option<bool>,
    pub bug_report_link: String,
    pub enable_code_of_conduct: bool,
    pub max_tick_time: i64,
    pub sync_chunk_writes: bool,
    pub enable_rcon: bool,
    pub rcon_port: i32,
    pub rcon_password: String,
    pub broadcast_rcon_to_ops: bool,
    pub enable_query: bool,
    pub query_port: i32,
    pub management: ManagementProperties,
    pub use_native_transport: bool,
    pub rate_limit: i32,
    pub text_filtering_config: String,
    pub text_filtering_version: i32,
    pub status_heartbeat_interval: i32,
    stored: Stored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthHash {
    Sha256,
    Bcrypt,
    Argon2Id,
}

impl AuthHash {
    fn from_index(index: u8) -> AuthHash {
        match index {
            1 => AuthHash::Bcrypt,
            2 => AuthHash::Argon2Id,
            _ => AuthHash::Sha256,
        }
    }
}

#[derive(Clone)]
pub struct ManagementProperties {
    pub enabled: bool,
    pub host: String,
    pub port: i32,
    pub secret: String,
    pub tls_enabled: bool,
    pub tls_keystore: String,
    pub tls_keystore_password: String,
    pub allowed_origins: String,
}

#[derive(Clone)]
struct Stored {
    path: Option<PathBuf>,
    comment: String,
    values: HashMap<String, String>,
    choices: HashMap<String, Vec<String>>,
}

impl ServerProperties {
    pub fn load_and_save(
        path: &Path,
        rules: &BTreeMap<String, Rule>,
        comment: &str,
    ) -> Result<ServerProperties, String> {
        let values = match fs::read(path) {
            Ok(bytes) => {
                let text = match str::from_utf8(&bytes) {
                    Ok(text) => text.to_owned(),
                    Err(_) => {
                        log::info_from(MAIN_THREAD, &format!("Failed to load properties as UTF-8 from file {}, trying ISO_8859_1", path.display()));
                        java_properties::decode_latin1(&bytes)
                    }
                };
                java_properties::parse(&text).map_err(|_| MALFORMED_ESCAPE.to_owned())?
            }
            Err(error) => {
                log::error_from(
                    MAIN_THREAD,
                    &format!("Failed to load properties from file: {}\n{}", path.display(), calcite_java::file_exception(path, &error)),
                );
                HashMap::new()
            }
        };
        ServerProperties::build(Some(path), rules, comment, values)
    }

    pub fn defaults(rules: &BTreeMap<String, Rule>) -> Result<ServerProperties, String> {
        ServerProperties::build(None, rules, "", HashMap::new())
    }

    fn build(path: Option<&Path>, rules: &BTreeMap<String, Rule>, comment: &str, mut values: HashMap<String, String>) -> Result<ServerProperties, String> {
        let legacy_pack_hash = values.get(LEGACY_PACK_HASH).cloned();
        let announce_player_achievements = values.get(LEGACY_ANNOUNCE_ACHIEVEMENTS).map(|value| value.eq_ignore_ascii_case("true"));
        for (key, rule) in rules {
            match normalize(values.get(key).map(String::as_str), rule)? {
                Some(value) => values.insert(key.clone(), value),
                None => values.remove(key),
            };
        }
        let stored = Stored {
            path: path.map(Path::to_path_buf),
            comment: comment.to_owned(),
            values,
            choices: rules
                .iter()
                .filter_map(|(key, rule)| match rule {
                    Rule::Enum { names, .. } => Some((key.clone(), names.clone())),
                    _ => None,
                })
                .collect(),
        };
        stored.store();
        let values = &stored.values;
        let read = Reader {
            values,
            rules,
        };
        let pack_settings = PackSettings {
            id: read.text("resource-pack-id")?,
            url: read.text("resource-pack")?,
            sha1: read.text("resource-pack-sha1")?,
            legacy_hash: legacy_pack_hash,
            required: read.bool("require-resource-pack")?,
            prompt: read.text("resource-pack-prompt")?,
        };
        Ok(ServerProperties {
            online_mode: read.bool("online-mode")?,
            auth_enabled: read.bool("auth-enabled")?,
            auth_database: read.text("auth-database")?,
            auth_hash: AuthHash::from_index(read.choice("auth-hash")?),
            auth_session_seconds: read.int("auth-session-seconds")?,
            auth_max_login_attempts: read.int("auth-max-login-attempts")?,
            skin_enabled: read.bool("skin-enabled")?,
            skin_database: read.text("skin-database")?,
            server_ip: read.text("server-ip")?,
            server_port: read.int("server-port")?,
            motd: read.text("motd")?,
            max_players: read.int("max-players")?,
            enable_status: read.bool("enable-status")?,
            enforce_secure_profile: read.bool("enforce-secure-profile")?,
            accepts_transfers: read.bool("accepts-transfers")?,
            level_name: read.text("level-name")?,
            network_compression_threshold: read.int("network-compression-threshold")?,
            region_file_compression: read.text("region-file-compression")?,
            white_list: read.bool("white-list")?,
            enforce_whitelist: read.bool("enforce-whitelist")?,
            op_permission_level: read.clamped("op-permission-level")? as u8,
            function_permission_level: read.clamped("function-permission-level")? as u8,
            difficulty: read.choice("difficulty")?,
            game_mode: read.choice("gamemode")?,
            force_game_mode: read.bool("force-gamemode")?,
            view_distance: read.int("view-distance")?,
            simulation_distance: read.int("simulation-distance")?,
            allow_flight: read.bool("allow-flight")?,
            player_idle_timeout: read.int("player-idle-timeout")?,
            log_ips: read.bool("log-ips")?,
            prevent_proxy_connections: read.bool("prevent-proxy-connections")?,
            broadcast_console_to_ops: read.bool("broadcast-console-to-ops")?,
            chat_spam_threshold_seconds: read.int("chat-spam-threshold-seconds")?,
            command_spam_threshold_seconds: read.int("command-spam-threshold-seconds")?,
            max_chained_neighbor_updates: read.int("max-chained-neighbor-updates")?,
            entity_broadcast_range_percentage: read.clamped("entity-broadcast-range-percentage")?,
            spawn_protection: read.int("spawn-protection")?,
            level_seed: read.text("level-seed")?,
            level_type: read.lowercase("level-type")?,
            generator_settings: read.json("generator-settings")?,
            generate_structures: read.bool("generate-structures")?,
            hardcore: read.bool("hardcore")?,
            initial_enabled_packs: read.text("initial-enabled-packs")?,
            initial_disabled_packs: read.text("initial-disabled-packs")?,
            pause_when_empty_seconds: read.int("pause-when-empty-seconds")?,
            key_rotation_period_seconds: read.int("key-rotation-period-seconds")?,
            allowed_connection_ids: read.text("allowed-connection-ids")?,
            enable_legacy_status: read.bool("enable-legacy-status")?,
            status_contact_details: read.text("status-contact-details")?,
            max_world_size: read.clamped("max-world-size")?,
            hide_online_players: read.bool("hide-online-players")?,
            server_pack: server_pack(&pack_settings, MAIN_THREAD),
            pack_settings,
            announce_player_achievements,
            bug_report_link: read.text("bug-report-link")?,
            enable_code_of_conduct: read.bool("enable-code-of-conduct")?,
            max_tick_time: read.long("max-tick-time")?,
            sync_chunk_writes: read.bool("sync-chunk-writes")?,
            enable_rcon: read.bool("enable-rcon")?,
            rcon_port: read.int("rcon.port")?,
            rcon_password: read.text("rcon.password")?,
            broadcast_rcon_to_ops: read.bool("broadcast-rcon-to-ops")?,
            enable_query: read.bool("enable-query")?,
            query_port: read.int("query.port")?,
            management: ManagementProperties {
                enabled: read.bool("management-server-enabled")?,
                host: read.text("management-server-host")?,
                port: read.int("management-server-port")?,
                secret: read.secret("management-server-secret")?,
                tls_enabled: read.bool("management-server-tls-enabled")?,
                tls_keystore: read.text("management-server-tls-keystore")?,
                tls_keystore_password: read.text("management-server-tls-keystore-password")?,
                allowed_origins: read.text("management-server-allowed-origins")?,
            },
            status_heartbeat_interval: read.int("status-heartbeat-interval")?,
            use_native_transport: read.bool("use-native-transport")?,
            rate_limit: read.int("rate-limit")?,
            text_filtering_config: read.text("text-filtering-config")?,
            text_filtering_version: read.int("text-filtering-version")?,
            stored,
        })
    }
}

impl Stored {
    pub(super) fn update(&mut self, key: &str, value: String) {
        self.values.insert(key.to_owned(), value);
        self.store();
    }

    pub(super) fn update_choice(&mut self, key: &str, index: u8) {
        let name = self.choices.get(key).and_then(|names| names.get(usize::from(index))).cloned().unwrap_or_default();
        self.update(key, name);
    }

    fn store(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let text = java_properties::store(
            &self.values,
            &self.comment,
            &date::date_to_string(&calcite_java::time_zone::now()),
            false,
        );
        if fs::write(path, text).is_err() {
            log::error(&format!("Failed to store properties to file: {}", path.display()));
        }
    }
}

