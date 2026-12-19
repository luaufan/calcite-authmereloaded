use std::io::{self, BufRead};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use calcite_data::VERSION_NAME;
use tokio::time::sleep;

use crate::config::{Config, Rule};
use crate::favicon;
use crate::embedded::{Embedded, read_control};
use crate::hosting;
use crate::game::{Host, LOAD_FAILED, Settings, Startup, StartupPacks, Stop, Unstarted};
use crate::log;
use crate::management::{self, ManagementServer, Notifier};
use crate::messages::{Event, EventSender};
use crate::network::LiveFlags;
use crate::wake::Wake;
use crate::network::{self, NetworkState};
use crate::players::{OldUsers, PlayerLists, USER_CACHE, UserCache, old_lists_removed};
use crate::properties::ServerProperties;
use crate::registry_sync::RegistrySync;
use crate::services::Services;
use crate::status::{StatusBoard, StatusReplies, StatusSnapshot};
use crate::options::Options;
use crate::remote::{query, rcon};
use crate::server_thread::{self, ServerThread};
use crate::watchdog::{self, TickClock};
use crate::{code_of_conduct, server_links};
use crate::world::session_lock::SessionLock;
use crate::world::validation::DirectoryValidator;
use crate::world::{Distances, World, creation};

const FLUSH_TIME: Duration = Duration::from_secs(1);
const IDLE_WORKER_TIME: Duration = Duration::from_secs(60);
const FLUSH_POLL: Duration = Duration::from_millis(10);
const GAME_MODE: &str = "gamemode";
use crate::log::MAIN_THREAD;
const SERVER_THREAD: &str = "Server thread";
const CODE_OF_CONDUCT: &str = "codeofconduct";
#[cfg(not(windows))]
const NATIVE_IO_EXCEPTION: &str = "io.netty.channel.unix.Errors$NativeIoException";
#[cfg(windows)]
const BIND_EXCEPTION: &str = "java.net.BindException";
#[cfg(windows)]
const WINSOCK_ERRORS: [(i32, &str); 3] = [(10013, "Permission denied"), (10048, "Address already in use"), (10049, "Cannot assign requested address")];
const NOT_INITIALIZED: &str = "java.lang.IllegalStateException: Failed to initialize server";
const NEWLINE: u8 = b'\n';
const CARRIAGE_RETURN: u8 = b'\r';
const INTERRUPTED_EXIT: u8 = 130;
#[cfg(unix)]
const TERMINATED_EXIT: u8 = 143;

pub async fn run(mut properties: ServerProperties, config: &Config, options: &Options, embedded: Option<&Embedded>) -> ExitCode {
    let services = match Services::start(&config.services) {
        Ok(services) => Arc::new(services),
        Err(error) => {
            log::error(&format!("Failed to start the services thread: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let mut user_cache = match UserCache::load(&options.universe().join(USER_CACHE)) {
        Ok(user_cache) => user_cache,
        Err(error) => {
            log::error(&format!(
                "Failed to start the minecraft server
{error}"
            ));
            return ExitCode::SUCCESS;
        }
    };
    let management = match management::create(&properties.management, properties.status_heartbeat_interval, MAIN_THREAD) {
        Ok(management) => management,
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
{error}"));
            return ExitCode::SUCCESS;
        }
    };
    let notifier = Notifier::new(management.as_ref().map(ManagementServer::hub));
    let level_id = options.world().unwrap_or(&properties.level_name).to_owned();
    let world_dir = options.universe().join(&level_id);
    let validator = DirectoryValidator::read(&options.universe());
    let refused = match validator.validate_directory(&world_dir, true) {
        Ok(None) => None,
        Ok(Some(refusal)) => Some(refusal.exception()),
        Err(error) => Some(format!("java.io.IOException: {error}")),
    };
    if let Some(exception) = refused {
        log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server\n{exception}"));
        return ExitCode::SUCCESS;
    }
    let mut session = match SessionLock::create(&world_dir) {
        Ok(session) => session,
        Err(exception) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server\n{exception}"));
            return ExitCode::SUCCESS;
        }
    };
    let has_world_data = creation::has_world_data(&world_dir);
    if has_world_data && !crate::world::level_recovery::recover_level_data(&world_dir) {
        return ExitCode::SUCCESS;
    }
    if has_world_data && let Err(error) = crate::world::filefix::fix_world(&world_dir, &level_id, &mut session, &notifier) {
        log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
{error}"));
        return ExitCode::SUCCESS;
    }
    if options.has("safeMode") {
        log::warn_from(MAIN_THREAD, "Safe mode active, only vanilla datapack will be loaded");
    }
    let Some(startup_packs) = crate::game::select_startup_packs((&world_dir, validator), has_world_data, &properties, (options, &config.configuration)) else {
        return ExitCode::SUCCESS;
    };
    crate::game::set_extensions(properties.auth_enabled, properties.skin_enabled);
    let loaded = if has_world_data {
        creation::saved_start(&world_dir)
    } else {
        creation::create(&properties, (options.has("bonusChest"), options.has("demo"))).map(creation::Start::Created)
    };
    let origin = match loaded {
        Ok(origin) => origin,
        Err(error) => {
            log::warn_from(MAIN_THREAD, &format!("Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode
{error}"));
            return ExitCode::SUCCESS;
        }
    };
    let spawned = server_thread::spawn(startup_packs, (properties.function_permission_level, LOAD_FAILED), config.crash_report.clone(), |_| {});
    let ServerThread { handle: server_thread, resources: resources_loaded, start, ready: loaded, announce, finished: game_finished } = match spawned {
        Ok(server_thread) => server_thread,
        Err(error) => {
            log::error(&format!("Failed to start the server thread: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let StartupPacks { packs, world: registries, offered } = match resources_loaded.recv() {
        Ok(Ok(startup_packs)) => startup_packs,
        Ok(Err(failure)) => {
            log::warn_from(MAIN_THREAD, &failure);
            return ExitCode::SUCCESS;
        }
        Err(_) => return ExitCode::FAILURE,
    };
    let distances = Distances {
        view: properties.view_distance,
        simulation: properties.simulation_distance,
    };
    let wake = Wake::default();
    let (sender, received) = mpsc::channel();
    let events = EventSender::new(sender, wake.clone());
    let performance = std::sync::Arc::new(crate::performance::Performance::load(&config.performance));
    let gui = if crate::gui::wanted(options.has(crate::options::NOGUI)) { crate::gui::show(&config.gui, events.clone(), std::sync::Arc::clone(&performance)) } else { None };
    if let Some(hub) = notifier.hub() {
        hub.attach(events.clone());
    }
    let setup = (config.play.chunk_loader_threads, distances, performance);
    crate::world::upgrader::run_if_asked(&world_dir, origin.settings(), options);
    let mut world = match World::load(&world_dir, origin, setup, crate::game::generation_hooks(), &wake) {
        Ok(world) => world,
        Err(error) => {
            log::error(&format!("Failed to load the world: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let loaded_play = (world.data.saved_game_type, world.data.saved_difficulty);
    let owner = embedded.map(|embedded| embedded.owner.id);
    if owner.is_some() {
        (properties.game_mode, properties.difficulty) = loaded_play;
    } else {
        let loaded_level = packs.level_save(None, loaded_play, (options.has("demo") && world.created, None));
        if let Err(error) = world.data.save(&world_dir, &loaded_level) {
            log::error_from(MAIN_THREAD, &format!("Failed to save level {}\n{error}", world_dir.display()));
        }
    }
    crate::game::create_player_folder(&world_dir);
    let unstarted = |world| Unstarted {
        world,
        packs: &packs,
        game_type: properties.game_mode,
        demo: options.has("demo"),
        owner,
    };
    let text_filter = match crate::text_filter::read(&properties.text_filtering_config, properties.text_filtering_version, MAIN_THREAD) {
        Ok(settings) => settings.map(|settings| crate::text_filter::TextFilter::new(settings, events.clone())),
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server\n{error}"));
            return ExitCode::SUCCESS;
        }
    };
    let bug_report_link = server_links::bug_report_link(&properties.bug_report_link, MAIN_THREAD);
    let code_of_conduct = if properties.enable_code_of_conduct {
        match code_of_conduct::read(Path::new(CODE_OF_CONDUCT)) {
            Ok(texts) => texts,
            Err(error) => {
                log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
java.lang.IllegalArgumentException: {error}"));
                return ExitCode::SUCCESS;
            }
        }
    } else {
        Vec::new()
    };
    let sync = match RegistrySync::build(&config.configuration, bug_report_link.as_deref(), &registries, &offered) {
        Ok(sync) => Arc::new(sync),
        Err(error) => {
            log::error(&format!("Failed to encode the registry packets: {error:?}"));
            return ExitCode::FAILURE;
        }
    };
    drop(registries);
    let port = match options.port() {
        Ok(port) if port < 0 => properties.server_port,
        Ok(port) => port,
        Err(error) => {
            log::error_from(MAIN_THREAD, &format!("Failed to start the minecraft server
{error}"));
            return ExitCode::SUCCESS;
        }
    };
    if let Some(hub) = notifier.hub() {
        hub.server_created();
    }
    let keys = crate::session_keys::ServerKeys::new(properties.key_rotation_period_seconds);
    let ip = &properties.server_ip;
    if embedded.is_some() {
        log::info(&format!("Starting integrated minecraft server version {VERSION_NAME}"));
    } else {
        log::info(&format!("Starting minecraft server version {VERSION_NAME}"));
        log::info("Loading properties");
        log::info(&format!("Default game type: {}", game_type_name(config, properties.game_mode)));
        log::info(&format!("Starting Minecraft server on {}:{port}", if ip.is_empty() { "*" } else { ip }));
    }
    let listener = match network::bind(ip, port, config.network.listen_backlog) {
        Ok(listener) => listener,
        Err(error) => {
            log::warn("**** FAILED TO BIND TO PORT!");
            log::warn(&format!("The exception was: {}", bind_exception(&error)));
            log::warn("Perhaps a server is already running on that port?");
            return crashed(config, NOT_INITIALIZED, unstarted(&mut world));
        }
    };
    if !properties.online_mode {
        log::warn("**** SERVER IS RUNNING IN OFFLINE/INSECURE MODE!");
        log::warn("The server will make no attempt to authenticate usernames. Beware.");
        log::warn(
            "While this makes the game possible to play without internet access, it also opens up the ability for hackers to connect with any username they choose.",
        );
        log::warn("To change this, set \"online-mode\" to \"true\" in the server.properties file.");
    }
    let bound = listener.local_addr().map_or(port, |address| i32::from(address.port()));
    let host = match embedded.map(|embedded| hosting::start(config, (embedded, bound), &mut world)).transpose() {
        Ok(host) => host,
        Err(error) => {
            log::error(&format!("Failed to start the LAN listener: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let mut players = match &host {
        Some(host) => hosting::players(config, &properties, host, &world),
        None => match dedicated_players(&properties, (&services, &mut user_cache), &world_dir) {
            Ok(players) => players,
            Err(exception) => return crashed(config, &exception, unstarted(&mut world)),
        },
    };
    players.set_notifier(notifier.clone());
    if let Some(host) = &host {
        properties.motd = host.motd().to_owned();
    }
    let lan = host.as_ref().map(Host::lan);
    let live = Arc::new(LiveFlags {
        replies_to_status: AtomicBool::new(properties.enable_status),
        accepts_transfers: AtomicBool::new(properties.accepts_transfers),
    });
    let console = events.clone();
    let embedded_input = host.is_some();
    if let Err(error) = thread::Builder::new()
        .name("Server console handler".to_owned())
        .spawn(move || if embedded_input { read_control(&console) } else { read_console(&console) })
    {
        log::error(&format!("Failed to start the console thread: {error}"));
        return ExitCode::FAILURE;
    }
    let open = Arc::new(AtomicUsize::new(0));
    let level_started = Instant::now();
    if host.is_none() {
        log::info(&format!("Preparing level \"{level_id}\""));
    }
    let (favicon, icon_error) = match favicon::load(&world_dir) {
        Ok(favicon) => (favicon, None),
        Err(error) => (None, Some(error)),
    };
    let settings = settings(config, &properties, options.has("demo"));
    let favicon_url = favicon.as_deref().map(favicon::data_url);
    let snapshot = StatusSnapshot {
        favicon: favicon_url.as_deref(),
        online: 0,
        sample: &[],
        enforces_secure_chat: services.enforces_secure_profile(&properties),
    };
    let status = Arc::new(StatusBoard::new(StatusReplies::build(&properties, &snapshot, Vec::new())));
    let tick_clock = Arc::new(TickClock::new(config.game.tick_millis as f32));
    let state = Arc::new(NetworkState {
        replies: Arc::clone(&status),
        live: Arc::clone(&live),
        online_mode: properties.online_mode,
        prevent_proxy_connections: properties.prevent_proxy_connections,
        allowed_connection_ids: (!properties.allowed_connection_ids.is_empty())
            .then(|| properties.allowed_connection_ids.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect()),
        legacy_status: properties.enable_legacy_status,
        keys,
        compression_threshold: crate::messages::requested_compression(properties.network_compression_threshold),
        services: Arc::clone(&services),
        log_ips: properties.log_ips,
        read_timeout: Duration::from_secs(config.network.read_timeout_seconds),
        rate_limit: properties.rate_limit,
        sync: Arc::clone(&sync),
        events: events.clone(),
        open: Arc::clone(&open),
        notifier: notifier.clone(),
        connections: AtomicU64::new(0),
        owner: embedded.map(|embedded| embedded.owner.clone()),
    });
    if let Some(lan) = &lan {
        lan.attach(Arc::clone(&state));
    }
    let startup = Startup {
        tick_clock: Arc::clone(&tick_clock),
        status: Arc::clone(&status),
        code_of_conduct,
        settings,
        properties: properties.clone(),
        players,
        user_cache,
        sync,
        world,
        favicon: favicon.clone(),
        icon_error,
        services: Arc::clone(&services),
        events: events.clone(),
        notifier,
        live,
        text_filter,
        gui: gui.clone(),
        host,
    };
    let game_open = Arc::clone(&open);
    let stop = events.clone();
    if start.send((received, wake, game_open, startup, packs)).is_err() {
        return ExitCode::FAILURE;
    }
    match loaded.recv() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            log::error(&format!("Failed to load the world: {error}"));
            return ExitCode::FAILURE;
        }
        Err(_) => return ExitCode::FAILURE,
    }
    if lan.is_none() {
        log::info(&format!(
            "Done ({}s)! For help, type \"help\"",
            calcite_java::format_fixed(level_started.elapsed().as_secs_f64(), 3)
        ));
    }
    if let Some(link) = &gui {
        link.set_running(&properties.server_ip, port);
    }
    let query = if properties.enable_query {
        log::info("Starting GS4 status listener");
        query::create(&properties, port, &level_id, Arc::clone(&status), SERVER_THREAD)
    } else {
        None
    };
    let rcon = if properties.enable_rcon {
        log::info("Starting remote control listener");
        rcon::create(&properties, stop.clone(), SERVER_THREAD)
    } else {
        None
    };
    if let Err(error) = watchdog::start(tick_clock, properties.max_tick_time, stop.clone(), config.crash_report.clone()) {
        log::error(&format!("Failed to start the watchdog thread: {error}"));
    }
    drop(announce);
    let signalled = tokio::select! {
        () = network::accept(listener, state) => None,
        code = shutdown_requested() => Some(code),
        _ = game_finished => None,
    };
    let _ = stop.send(Event::Stop);
    let stop = server_thread.join();
    if let Some(rcon) = rcon {
        rcon.stop(SERVER_THREAD);
    }
    if let Some(query) = query {
        query.stop(SERVER_THREAD);
    }
    if let Some(management) = management {
        management.stop();
    }
    let flush_deadline = Instant::now() + FLUSH_TIME;
    while open.load(Ordering::Relaxed) > 0 && Instant::now() < flush_deadline {
        sleep(FLUSH_POLL).await;
    }
    if matches!(stop, Ok(Stop::Failed)) && signalled.is_none() {
        tokio::select! {
            () = sleep(IDLE_WORKER_TIME) => {}
            code = shutdown_requested() => return ExitCode::from(code),
        }
    }
    signalled.map_or(ExitCode::SUCCESS, ExitCode::from)
}

fn dedicated_players(properties: &ServerProperties, (services, user_cache): (&Arc<Services>, &mut UserCache), world_dir: &Path) -> Result<PlayerLists, String> {
    let mut old_users = OldUsers {
        online: properties.online_mode,
        services,
        cache: user_cache,
        op_level: properties.op_permission_level,
        world: world_dir,
    };
    if old_users.convert()? {
        user_cache.save();
    }
    if !old_lists_removed() {
        return Err(NOT_INITIALIZED.to_owned());
    }
    PlayerLists::load(properties)
}

pub fn settings(config: &Config, properties: &ServerProperties, demo: bool) -> Settings {
    Settings {
        tick: Duration::from_millis(config.game.tick_millis),
        compression_threshold: properties.network_compression_threshold,
        max_login_ticks: config.login.max_ticks,
        keep_alive_millis: config.configuration.keep_alive_millis,
        play: config.play.clone(),
        tracking: config.tracking.clone(),
        default_game_mode: properties.game_mode,
        brand: config.configuration.brand.clone(),
        first_autosave_ticks: config.game.first_autosave_ticks,
        autosave_seconds: config.game.autosave_seconds,
        min_autosave_ticks: config.game.min_autosave_ticks,
        profile_cache_idle: Duration::from_secs(config.services.profile_cache_idle_minutes * 60),
        profile_cache_size: config.services.profile_cache_size,
        demo,
    }
}

fn read_console(events: &EventSender) {
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(NEWLINE, &mut line) {
            Ok(0) => return,
            Ok(_) => {
                if line.last() == Some(&NEWLINE) {
                    line.pop();
                }
                if line.last() == Some(&CARRIAGE_RETURN) {
                    line.pop();
                }
                for part in line.split(|&byte| byte == CARRIAGE_RETURN) {
                    let text = String::from_utf8_lossy(part).into_owned();
                    if events.send(Event::Console(text)).is_err() {
                        return;
                    }
                }
            }
            Err(error) => {
                log::error(&format!("Exception handling console input: {error}"));
                return;
            }
        }
    }
}

fn game_type_name(config: &Config, game_mode: u8) -> String {
    match config.properties.get(GAME_MODE) {
        Some(Rule::Enum { names, .. }) => names
            .get(usize::from(game_mode))
            .map(|name| name.to_uppercase())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

async fn shutdown_requested() -> u8 {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            return tokio::select! {
                _ = tokio::signal::ctrl_c() => INTERRUPTED_EXIT,
                _ = terminate.recv() => TERMINATED_EXIT,
            };
        }
    }
    let _ = tokio::signal::ctrl_c().await;
    INTERRUPTED_EXIT
}

fn crashed(config: &Config, exception: &str, unstarted: Unstarted) -> ExitCode {
    config.crash_report.server_crash(exception);
    log::info("Stopping server");
    log::info("Saving worlds");
    unstarted.save();
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn bind_exception(error: &io::Error) -> String {
    let reason = error.raw_os_error().and_then(|code| WINSOCK_ERRORS.iter().find(|known| known.0 == code)).map_or_else(|| error.to_string(), |known| known.1.to_owned());
    format!("{BIND_EXCEPTION}: {reason}: bind")
}

#[cfg(not(windows))]
fn bind_exception(error: &io::Error) -> String {
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let text = error.to_string();
    let reason = text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text);
    format!("{NATIVE_IO_EXCEPTION}: bind(..) failed with error(-{code}): {reason}")
}
