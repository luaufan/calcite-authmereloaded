use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc;

use crate::config::Config;
use crate::game::{HeadlessRun, Packs, Startup, create_player_folder, failure_with, generation_hooks, load_startup_registries};
use crate::gametest_main::LEVEL_NAME;
use crate::log::{self, MAIN_THREAD};
use crate::management::Notifier;
use crate::messages::EventSender;
use crate::network::LiveFlags;
use crate::players::{PlayerLists, USER_CACHE, UserCache};
use crate::properties::ServerProperties;
use crate::registry_sync::RegistrySync;
use crate::server_thread::{self, ServerThread};
use crate::services::Services;
use crate::status::{StatusBoard, StatusReplies, StatusSnapshot};
use crate::wake::Wake;
use crate::watchdog::TickClock;
use crate::world::session_lock::SessionLock;
use crate::world::{Distances, World, creation};

const LOAD_FAILED: &str = "Failed to load vanilla datapack, bit oops";
const SYSTEM_EXIT_FAILURE: u8 = 255;
const OWNER_PERMISSIONS: u8 = 4;
const ALL_PERMISSIONS: u8 = 0;
const MAX_PLAYERS: i32 = 1;
const NO_DISTANCE: i32 = 0;

fn game_test_properties(config: &Config) -> Result<ServerProperties, String> {
    let mut properties = ServerProperties::defaults(&config.properties)?;
    (properties.game_mode, properties.difficulty) = creation::GAME_TEST_PLAY;
    properties.function_permission_level = OWNER_PERMISSIONS;
    properties.op_permission_level = ALL_PERMISSIONS;
    properties.max_players = MAX_PLAYERS;
    properties.view_distance = NO_DISTANCE;
    properties.simulation_distance = NO_DISTANCE;
    properties.pause_when_empty_seconds = 0;
    properties.spawn_protection = 0;
    properties.rate_limit = 0;
    properties.chat_spam_threshold_seconds = 0;
    properties.command_spam_threshold_seconds = 0;
    properties.sync_chunk_writes = true;
    properties.broadcast_console_to_ops = false;
    properties.broadcast_rcon_to_ops = false;
    properties.enforce_secure_profile = false;
    properties.use_native_transport = false;
    Ok(properties)
}

fn load_failed(exception: &str) -> ExitCode {
    log::warn_from(MAIN_THREAD, &format!("{LOAD_FAILED}\n{exception}"));
    ExitCode::from(SYSTEM_EXIT_FAILURE)
}

pub fn run(config: &Config, universe: &Path, session: SessionLock, test_run: HeadlessRun) -> ExitCode {
    let world_dir = universe.join(LEVEL_NAME);
    let properties = match game_test_properties(config) {
        Ok(properties) => properties,
        Err(error) => {
            log::error(&format!("Invalid built-in server.toml: {error}"));
            return ExitCode::FAILURE;
        }
    };
    if let Err(problem) = calcite_world::configure_region_compression(&properties.region_file_compression) {
        log::error_from(MAIN_THREAD, &problem);
    }
    calcite_world::configure_sync_writes(properties.sync_chunk_writes);
    log::use_native_transport(properties.use_native_transport);
    let (packs, lists) = Packs::configure_game_test(&world_dir, universe);
    let startup_packs = match load_startup_registries(packs, &config.configuration) {
        Ok(startup_packs) => startup_packs,
        Err(errors) => {
            log::warn_from(MAIN_THREAD, &failure_with(LOAD_FAILED, &errors));
            return ExitCode::from(SYSTEM_EXIT_FAILURE);
        }
    };
    let created = match creation::create_game_test(lists) {
        Ok(created) => created,
        Err(error) => return load_failed(&error),
    };
    let sync = match RegistrySync::build(&config.configuration, None, &startup_packs.world, &startup_packs.offered) {
        Ok(sync) => Arc::new(sync),
        Err(error) => {
            log::error(&format!("Failed to encode the registry packets: {error:?}"));
            return ExitCode::FAILURE;
        }
    };
    let spawned = server_thread::spawn(startup_packs, (properties.function_permission_level, LOAD_FAILED), config.crash_report.clone(), move |game| {
        game.start_headless(test_run)
    });
    let ServerThread { handle, resources, start, ready, announce, finished: _finished } = match spawned {
        Ok(server_thread) => server_thread,
        Err(error) => {
            log::error(&format!("Failed to start the server thread: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let packs = match resources.recv() {
        Ok(Ok(startup_packs)) => startup_packs.packs,
        Ok(Err(failure)) => {
            log::warn_from(MAIN_THREAD, &failure);
            return ExitCode::from(SYSTEM_EXIT_FAILURE);
        }
        Err(_) => return ExitCode::FAILURE,
    };
    let services = Arc::new(Services::offline(&config.services));
    let user_cache = match UserCache::load(&universe.join(USER_CACHE)) {
        Ok(user_cache) => user_cache,
        Err(error) => {
            log::error(&format!("Failed to start the minecraft server\n{error}"));
            return ExitCode::FAILURE;
        }
    };
    let wake = Wake::default();
    let (sender, received) = mpsc::channel();
    let events = EventSender::new(sender, wake.clone());
    let distances = Distances { view: properties.view_distance, simulation: properties.simulation_distance };
    let world = match World::load(&world_dir, creation::Start::Created(created), (config.play.chunk_loader_threads, distances, std::sync::Arc::new(crate::performance::Performance::unlimited())), generation_hooks(), &wake) {
        Ok(world) => world,
        Err(error) => {
            log::error(&format!("Failed to load the world: {error}"));
            return ExitCode::FAILURE;
        }
    };
    create_player_folder(&world_dir);
    let snapshot = StatusSnapshot { favicon: None, online: 0, sample: &[], enforces_secure_chat: false };
    let status = Arc::new(StatusBoard::new(StatusReplies::build(&properties, &snapshot, Vec::new())));
    let startup = Startup {
        tick_clock: Arc::new(TickClock::new(config.game.tick_millis as f32)),
        status,
        code_of_conduct: Vec::new(),
        settings: crate::server::settings(config, &properties, false),
        players: PlayerLists::unloaded(properties.max_players),
        properties,
        user_cache,
        sync,
        world,
        favicon: None,
        icon_error: None,
        services,
        events,
        notifier: Notifier::default(),
        live: Arc::new(LiveFlags { replies_to_status: AtomicBool::new(false), accepts_transfers: AtomicBool::new(false) }),
        text_filter: None,
        gui: None,
        host: None,
    };
    if start.send((received, wake, Arc::new(AtomicUsize::new(0)), startup, packs)).is_err() {
        return ExitCode::FAILURE;
    }
    match ready.recv() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            log::error(&format!("Failed to load the world: {error}"));
            return ExitCode::FAILURE;
        }
        Err(_) => return ExitCode::FAILURE,
    }
    drop(announce);
    let stopped = handle.join();
    drop(session);
    match stopped {
        Ok(_) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
