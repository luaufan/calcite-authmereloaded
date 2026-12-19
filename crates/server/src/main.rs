mod clock;
mod code_of_conduct;
mod config;
mod consent;
mod crash_details;
mod crash_report;
mod connection;
mod crafting;
mod embedded;
mod eula;
mod favicon;
mod file_util;
mod game;
mod game_files;
mod gametest_main;
mod gametest_server;
mod gui;
mod hosting;
mod java_regex;
mod json_nbt;
mod log;
mod log_file;
mod management;
mod messages;
mod nbt_strings;
mod network;
mod options;
mod outbox;
mod performance;
mod physics;
mod players;
mod properties;
mod registry_sync;
mod remote;
mod server;
mod server_thread;
mod session_keys;
mod server_links;
mod server_pack;
mod services;
mod status;
mod system_info;
mod system_report;
mod text_filter;
mod uncaught;
mod usage_stats;
mod wake;
mod watchdog;
mod world;

use calcite_byte_compare as _;


use std::env;
use std::path::{Path, absolute};
use std::process::ExitCode;
use std::time::SystemTime;

use config::Config;
use embedded::Embedded;
use options::Options;
use properties::ServerProperties;

use crate::log::MAIN_THREAD;

const GAME_TEST_MAIN: &str = "gametest";

fn main() -> ExitCode {
    calcite_allocator::tune();
    clock::read_speed();
    log_file::open(SystemTime::now());
    crash_details::install();
    let mut args = env::args().skip(1).peekable();
    if args.next_if(|arg| arg == GAME_TEST_MAIN).is_some() {
        return gametest_main::run(args);
    }
    let options = match Options::parse(&options::SERVER, args) {
        Ok(options) => options,
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
{error}"));
            return ExitCode::SUCCESS;
        }
    };
    if gui::wanted(options.has(options::NOGUI)) {
        log::queue_for_gui();
    }
    if options.has("help") {
        eprint!("{}", options::HELP);
        return ExitCode::SUCCESS;
    }
    if let Some(pid_file) = options.pid_file()
        && let Err(error) = std::fs::write(&pid_file, std::process::id().to_string())
    {
        let cause = calcite_java::file_exception(&pid_file, &error);
        log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
java.io.UncheckedIOException: {cause}
Caused by: {cause}"));
        return ExitCode::SUCCESS;
    }
    if options.has("jfrProfile") {
        log::warn_from(MAIN_THREAD, "Java Flight Recorder profiling is not available in Calcite");
    }
    let init_settings = options.has("initSettings");
    let (config, embedded) = match bootstrap(true) {
        Ok(started) => started,
        Err(code) => return code,
    };
    let settings_path = Path::new("server.properties");
    let loaded = match &embedded {
        Some(embedded) => embedded::integrated_properties(&config.properties, &config.embedded, &embedded.options),
        None => ServerProperties::load_and_save(settings_path, &config.properties, &config.files.properties_comment),
    };
    let properties = match loaded {
        Ok(properties) => properties,
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server\n{error}"));
            return ExitCode::SUCCESS;
        }
    };
    if let Err(problem) = calcite_world::configure_region_compression(&properties.region_file_compression) {
        log::error_from(MAIN_THREAD, &problem);
    }
    calcite_world::configure_sync_writes(properties.sync_chunk_writes);
    log::use_native_transport(properties.use_native_transport);
    if embedded.is_none()
        && let Some(code) = check_eula(&config, settings_path, init_settings)
    {
        return code;
    }
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.network.io_threads.min(cores))
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error(&format!("Failed to start the network threads: {error}"));
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(server::run(properties, &config, &options, embedded.as_ref()))
}

fn check_eula(config: &Config, settings_path: &Path, init_settings: bool) -> Option<ExitCode> {
    let eula_path = Path::new("eula.txt");
    let agreed = eula::agreed(eula_path, &config.files.eula_comment);
    if usage_stats::available() {
        consent::load(eula_path, &config.files);
    }
    if init_settings {
        log::info_from(
            MAIN_THREAD,
            &format!(
                "Initialized '{}' and '{}'",
                absolute(settings_path).unwrap_or_default().display(),
                absolute(eula_path).unwrap_or_default().display()
            ),
        );
        return Some(ExitCode::SUCCESS);
    }
    if !agreed {
        log::info_from(MAIN_THREAD, "You need to agree to the EULA in order to run the server. Go to eula.txt for more info.");
        return Some(ExitCode::SUCCESS);
    }
    None
}

fn bootstrap(embeddable: bool) -> Result<(Config, Option<Embedded>), ExitCode> {
    let config = match Config::load() {
        Ok(config) => config,
        Err(error) => {
            log::error(&format!("Invalid built-in server.toml: {error}"));
            return Err(ExitCode::FAILURE);
        }
    };
    let launched = if embeddable { Embedded::from_environment(&config.embedded) } else { Ok(None) };
    let embedded = match launched {
        Ok(embedded) => embedded,
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Invalid embedded launch: {error}"));
            return Err(ExitCode::FAILURE);
        }
    };
    if embedded.is_some() {
        embedded::enable_machine_lines(&config.embedded.line_prefix);
        calcite_data::select_commands(calcite_data::CommandSelection::Integrated);
    }
    if let Err(error) = game_files::load(&config.files, embedded.as_ref().map(|embedded| embedded.client_jar.as_path())) {
        log::error_from(MAIN_THREAD, &format!("{}\n{error}", config.files.game_files_failed));
        return Err(ExitCode::FAILURE);
    }
    game::component::install_text_codecs();
    calcite_items::install_logger(calcite_items::Logger { warn: |line| log::warn(line), error: |line| log::error(line) });
    if let Err(problem) = calcite_items::check() {
        log::error(&format!("Invalid built-in item components: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = game::entities::projectile::check_throws() {
        log::error(&format!("Invalid built-in projectiles: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = world::check_upgrade_fixers() {
        log::error(&format!("Invalid built-in upgrade fixers: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = calcite_java::date::check_zone_names() {
        log::error(&format!("Invalid built-in zone names: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = management::check() {
        log::error(&format!("Invalid built-in management server data: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = game::entities::mob::check_raider_gear() {
        log::error(&format!("Invalid built-in raider gear: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    if let Err(problem) = game::check_spawning() {
        log::error(&format!("Invalid built-in spawning tuning: {problem}"));
        return Err(ExitCode::FAILURE);
    }
    Ok((config, embedded))
}
