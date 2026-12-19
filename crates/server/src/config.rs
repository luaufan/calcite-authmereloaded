use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::physics::Dimensions;

const BUILT_IN: &str = include_str!("../data/server.toml");
const MAX_BRAND_LENGTH: usize = 32767;
const MAX_BACKOFF_EXPONENT: u32 = 16;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    pub network: Network,
    pub game: Game,
    pub login: Login,
    pub services: Services,
    pub configuration: Configuration,
    pub play: Play,
    pub tracking: Tracking,
    pub files: Files,
    pub performance: crate::performance::PerformanceSettings,
    pub gui: crate::gui::GuiSettings,
    pub crash_report: crate::crash_report::CrashReports,
    pub profile_report: ReportType,
    pub chunk_io_report: ReportType,
    pub embedded: crate::embedded::EmbeddedSettings,
    pub properties: BTreeMap<String, Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Network {
    pub read_timeout_seconds: u64,
    pub listen_backlog: i32,
    pub event_loops_per_core: usize,
    pub io_threads: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Game {
    pub tick_millis: u64,
    pub first_autosave_ticks: i32,
    pub autosave_seconds: f32,
    pub min_autosave_ticks: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Login {
    pub max_ticks: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Services {
    pub prod_discovery_url: String,
    pub staging_discovery_url: String,
    pub connect_timeout_millis: u64,
    pub read_timeout_millis: u64,
    pub refresh_hours: u64,
    pub discovery_retry_minutes: u64,
    pub keys_retry_minutes: u64,
    pub max_backoff_exponent: u32,
    pub profile_cache_idle_minutes: u64,
    pub profile_cache_size: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Configuration {
    pub brand: String,
    pub client_brand: String,
    pub enabled_features: Vec<String>,
    pub known_pack_namespace: String,
    pub known_pack_id: String,
    pub keep_alive_millis: u64,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Play {
    pub start_chunks_per_tick: f32,
    pub min_chunks_per_tick: f32,
    pub max_chunks_per_tick: f32,
    pub max_unacknowledged_batches: i32,
    pub food: i32,
    pub saturation: f32,
    pub flying_speed: f32,
    pub walking_speed: f32,
    pub spawn_chunk_radius: i32,
    pub chunk_loader_threads: usize,
    pub poses: Poses,
    pub sprint_speed_bonus: f32,
    pub player_update_interval: u32,
    pub creative_block_range_bonus: f64,
    pub creative_entity_range_bonus: f64,
    pub waypoint_crouch_bonus: f64,
    pub creative_drop_spam_seconds: i32,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Poses {
    pub standing: Dimensions,
    pub crouching: Dimensions,
    pub swimming: Dimensions,
    pub fall_flying: Dimensions,
    pub spin_attack: Dimensions,
    pub sleeping: Dimensions,
    pub dying: Dimensions,
}

static BUILT_IN_POSES: LazyLock<Poses> = LazyLock::new(|| Config::load().expect("the built-in config is checked at startup").play.poses);

pub fn avatar_poses() -> &'static Poses {
    &BUILT_IN_POSES
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ReportType {
    pub header: String,
    pub comments: Vec<String>,
}

static PROFILE_REPORT: LazyLock<ReportType> = LazyLock::new(|| Config::load().expect("the built-in config is checked at startup").profile_report);
static CHUNK_IO_REPORT: LazyLock<ReportType> = LazyLock::new(|| Config::load().expect("the built-in config is checked at startup").chunk_io_report);

pub fn profile_report() -> &'static ReportType {
    &PROFILE_REPORT
}

pub fn chunk_io_report() -> &'static ReportType {
    &CHUNK_IO_REPORT
}

static EVENT_LOOPS: LazyLock<usize> = LazyLock::new(|| {
    let per_core = Config::load().expect("the built-in config is checked at startup").network.event_loops_per_core;
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    (cores * per_core).max(1)
});

pub fn event_loops() -> usize {
    *EVENT_LOOPS
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Tracking {
    pub player_range_chunks: i32,
    pub position_tolerance: f64,
    pub rotation_tolerance: i32,
    pub forced_position_period: i32,
    pub forced_sync_period: i32,
    pub motion_tolerance: f64,
    pub really_far: f32,
    pub azimuth_tolerance: f32,
    pub connection_reach: i32,
    pub waypoint_style: String,
    pub team_colors: [i32; 16],
    pub black_team_color: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Files {
    pub properties_comment: String,
    pub eula_comment: String,
    pub consent_comments: Vec<String>,
    pub consent_notice: String,
    pub game_download: String,
    pub game_files_failed: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case",
    deny_unknown_fields
)]
pub enum Rule {
    Bool {
        default: bool,
    },
    Int {
        default: i32,
    },
    Long {
        default: i64,
    },
    Text {
        default: String,
    },
    Lowercase {
        default: String,
    },
    Clamped {
        min: i32,
        max: i32,
        #[serde(default)]
        strict: bool,
        default: i32,
    },
    Enum {
        names: Vec<String>,
        out_of_range: OutOfRange,
        default: String,
    },
    Json {
        default: String,
    },
    Secret {
        length: usize,
        alphabet: String,
    },
    Removed,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
pub enum OutOfRange {
    Wrap,
    First,
}

impl Config {
    pub fn load() -> Result<Config, String> {
        let config: Config = toml::from_str(BUILT_IN).map_err(|error| error.to_string())?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), String> {
        if self.network.read_timeout_seconds == 0 {
            return Err("read-timeout-seconds must be above 0".to_owned());
        }
        if self.network.listen_backlog <= 0 {
            return Err("listen-backlog must be above 0".to_owned());
        }
        if self.network.event_loops_per_core == 0 {
            return Err("event-loops-per-core must be above 0".to_owned());
        }
        if self.network.io_threads == 0 {
            return Err("io-threads must be above 0".to_owned());
        }
        self.performance.validate()?;
        self.embedded.validate()?;
        self.gui.validate()?;
        if self.game.tick_millis == 0 {
            return Err("tick-millis must be above 0".to_owned());
        }
        if self.game.autosave_seconds.is_nan()
            || self.game.autosave_seconds <= 0.0
            || self.game.min_autosave_ticks < 1
            || self.game.first_autosave_ticks < 1
        {
            return Err("autosave values must be above 0".to_owned());
        }
        if self.services.discovery_retry_minutes == 0
            || self.services.keys_retry_minutes == 0
            || self.services.refresh_hours == 0
            || self.services.max_backoff_exponent > MAX_BACKOFF_EXPONENT
        {
            return Err("service retry and refresh intervals must be above 0, with a backoff exponent of at most 16".to_owned());
        }
        if self.configuration.keep_alive_millis == 0 {
            return Err("keep-alive-millis must be above 0".to_owned());
        }
        let play = &self.play;
        if !(play.min_chunks_per_tick > 0.0 && play.min_chunks_per_tick <= play.max_chunks_per_tick)
        {
            return Err("chunks per tick need 0 < min <= max".to_owned());
        }
        if play.max_unacknowledged_batches < 1 || play.spawn_chunk_radius < 0 {
            return Err(
                "max-unacknowledged-batches must be above 0 and spawn-chunk-radius not negative"
                    .to_owned(),
            );
        }
        let poses = [
            &play.poses.standing,
            &play.poses.crouching,
            &play.poses.swimming,
        ];
        if poses
            .iter()
            .any(|pose| !(pose.width > 0.0 && pose.height > 0.0))
        {
            return Err("pose widths and heights must be above 0".to_owned());
        }
        if play.player_update_interval == 0 {
            return Err("player-update-interval must be above 0".to_owned());
        }
        let tracking = &self.tracking;
        if tracking.player_range_chunks <= 0
            || tracking.forced_position_period <= 0
            || tracking.connection_reach < 0
            || tracking.rotation_tolerance < 0
            || !(tracking.position_tolerance >= 0.0 && tracking.motion_tolerance >= 0.0)
            || !(tracking.really_far >= 0.0 && tracking.azimuth_tolerance >= 0.0)
        {
            return Err("tracking ranges and periods must be above 0, tolerances not negative".to_owned());
        }
        if tracking.waypoint_style.is_empty() || tracking.waypoint_style.len() > MAX_BRAND_LENGTH {
            return Err(format!("waypoint-style must be 1 to {MAX_BRAND_LENGTH} bytes"));
        }
        if self.configuration.brand.encode_utf16().count() > MAX_BRAND_LENGTH {
            return Err("brand is longer than a packet string allows".to_owned());
        }
        if self.configuration.client_brand.encode_utf16().count() > MAX_BRAND_LENGTH {
            return Err("client-brand is longer than a packet string allows".to_owned());
        }
        for name in self.configuration.enabled_features.iter().chain([
            &self.configuration.known_pack_namespace,
            &self.configuration.known_pack_id,
        ]) {
            if name.is_empty() || name.len() > MAX_BRAND_LENGTH {
                return Err(format!("{name:?} must be 1 to {MAX_BRAND_LENGTH} bytes"));
            }
        }
        for comment in [&self.files.properties_comment, &self.files.eula_comment].into_iter().chain(&self.files.consent_comments) {
            if !comment.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
                return Err(format!("comment {comment:?} is not printable ASCII"));
            }
        }
        for (key, rule) in &self.properties {
            let problem = match rule {
                Rule::Clamped { min, max, .. } if min > max => Some("min is above max"),
                Rule::Enum { names, default, .. } if !names.contains(default) => {
                    Some("default is not one of names")
                }
                Rule::Secret { length, alphabet }
                    if *length == 0 || !(1..=256).contains(&alphabet.chars().count()) =>
                {
                    Some("needs a length and an alphabet of 1 to 256 characters")
                }
                _ => None,
            };
            if let Some(problem) = problem {
                return Err(format!("property {key}: {problem}"));
            }
        }
        Ok(())
    }
}
