use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::ops::Range;
use std::process::{self, Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::exchange;
use calcite_data::PROTOCOL_VERSION;
use calcite_parity::{scratch_dir, seeded_entities_agent, vanilla_server_with};
use calcite_protocol::handshake::Intent;

use super::clock;
use super::services::{MockServices, MojangKey};
use super::network_threads::record_probes;
use super::tape::Tape;
use super::{
    MANIFEST_DIR, broken_stats, chunks, configuration_tasks, connection_ids, console, custom_trials, datapacks, demo, ender_eyes, hardcore, entity_files, explorer_maps, far_structures, intention, locate, light, maps, nether_anchor, noise, portal_rules, players, regions, returning, saved, trial_spawners,
    crossing, portal_entities, portal_spawns, portals, registry_tags, reloading, send_frames, server_settings, services, speed, startup_properties, text_filter, tick_kick, travel,
    status_request, upgraded_world, wild_mobs, world, worldgen_pack,
};

const STARTUP_LIMIT: Duration = Duration::from_secs(180);
const STOP_LIMIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(100);
const CONSOLE_LIMIT: Duration = Duration::from_secs(10);
const STDOUT_LOG: &str = "stdout.log";
const STARTUP_TAIL: usize = 40;
const SERVER_THREAD: &str = "[Server thread/";
const TAPED_VANILLA: &str = "vanilla";
const TAPED_STARTUP: &str = "startup";
const TAPED_REQUESTS: &str = "requests.json";
const PROBE_WAIT: Duration = Duration::from_millis(500);
const PROBE_INTERVAL: Duration = Duration::from_millis(250);
const DISCOVERY_PROPERTY: &str = "-Dminecraft.api.discovery.host=";
const DISCOVERY_VARIABLE: &str = "MINECRAFT_API_DISCOVERY_HOST";
const SEEDED_VARIABLE: &str = "CALCITE_SEEDED_ENTITIES";
pub const GOAL_TRACE_VARIABLE: &str = "CALCITE_GOAL_TRACE";
pub const DRAW_TRACE_VARIABLE: &str = "CALCITE_DRAW_TRACE";
const OFFLINE_PROPERTIES: &str = "online-mode=false\nwhite-list=false\n";
const WHITELISTED_PROPERTIES: &str = "online-mode=false\n";
const ONLINE_PROPERTIES: &str = "online-mode=true\nwhite-list=false\nprevent-proxy-connections=true\n";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Offline,
    Whitelisted,
    Online,
}

impl Mode {
    fn properties(self) -> &'static str {
        match self {
            Mode::Offline => OFFLINE_PROPERTIES,
            Mode::Whitelisted => WHITELISTED_PROPERTIES,
            Mode::Online => ONLINE_PROPERTIES,
        }
    }
}

const SETPRIV: &str = "/usr/bin/setpriv";

struct Running(Arc<Mutex<Child>>);

impl Running {
    fn child(&self) -> MutexGuard<'_, Child> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut child = self.child();
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub struct Stopper(Vec<Arc<Mutex<Child>>>);

impl Stopper {
    pub fn kill(&self) -> bool {
        self.0.iter().fold(true, |killed, child| match child.try_lock() {
            Ok(mut child) => {
                let _ = child.kill();
                killed
            }
            Err(TryLockError::Poisoned(poisoned)) => {
                let _ = poisoned.into_inner().kill();
                killed
            }
            Err(TryLockError::WouldBlock) => false,
        })
    }
}

fn dies_with_parent(command: Command) -> Command {
    if !Path::new(SETPRIV).exists() {
        return command;
    }
    let mut wrapped = Command::new(SETPRIV);
    wrapped.args(["--pdeathsig", "KILL", "--"]).arg(command.get_program()).args(command.get_args());
    if let Some(dir) = command.get_current_dir() {
        wrapped.current_dir(dir);
    }
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => wrapped.env(key, value),
            None => wrapped.env_remove(key),
        };
    }
    wrapped
}

fn ours(dir: &Path, args: &[&str]) -> Command {
    calcite_parity::provide_game_jar(env!("CARGO_MANIFEST_DIR"), dir);
    let mut command = Command::new(env!("CARGO_BIN_EXE_calcite-server"));
    command.args(args).current_dir(dir).env_remove("DISPLAY");
    command
}

const SERVER_PORTS: Range<u16> = 20000..32768;
static HANDED_OUT: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());
static EXACT_SERVERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());
static EXACT_ITEM_SERVERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());

pub fn exact_pitches(address: SocketAddr) -> bool {
    EXACT_SERVERS.lock().expect("no exact server lookup panicked").contains(&address)
}

pub fn exact_items(address: SocketAddr) -> bool {
    EXACT_ITEM_SERVERS.lock().expect("no exact item server lookup panicked").contains(&address)
}

pub fn free_port() -> u16 {
    let mut handed_out = HANDED_OUT.lock().expect("no port request panicked");
    let span = SERVER_PORTS.end - SERVER_PORTS.start;
    let offset = (process::id() % u32::from(span)) as u16;
    let port = (0..span)
        .map(|step| SERVER_PORTS.start + (offset + step) % span)
        .find(|port| !handed_out.contains(port) && TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .expect("a port below the ephemeral range is free");
    handed_out.insert(port);
    port
}

const VIEW_DISTANCES: [(&str, u8); 26] = [
    (wild_mobs::PROTECTOR_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::TRADER_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::NOISE_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::SIEGE_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::NOISE_TICKS_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::NETHER_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (wild_mobs::END_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_DISTANCE),
    (far_structures::GROUP, far_structures::VIEW_DISTANCE),
    (explorer_maps::GROUP, explorer_maps::VIEW_DISTANCE),
    (locate::GROUP, explorer_maps::VIEW_DISTANCE),
    (ender_eyes::GROUP, explorer_maps::VIEW_DISTANCE),
    (maps::NETHER_GROUP, portals::VIEW_DISTANCE),
    (nether_anchor::GROUP, portals::VIEW_DISTANCE),
    (portal_rules::GROUP, portals::VIEW_DISTANCE),
    ("chunks", chunks::VIEW_DISTANCE),
    ("travel", travel::VIEW_DISTANCE),
    (noise::GROUP, noise::VIEW_DISTANCE),
    (upgraded_world::GROUP, upgraded_world::VIEW_DISTANCE),
    (worldgen_pack::GROUP, worldgen_pack::VIEW_DISTANCE),
    (speed::FLAT, speed::VIEW_DISTANCE),
    (speed::NOISE, speed::VIEW_DISTANCE),
    (portals::GROUP, portals::VIEW_DISTANCE),
    (crossing::GROUP, portals::VIEW_DISTANCE),
    (portal_entities::GROUP, portals::VIEW_DISTANCE),
    (reloading::GROUP, portals::VIEW_DISTANCE),
    (portal_spawns::GROUP, portals::VIEW_DISTANCE),
];
const VIEW_DISTANCE: u8 = 7;

fn view_distance(group: &str) -> u8 {
    VIEW_DISTANCES.iter().find(|(name, _)| *name == group).map_or(VIEW_DISTANCE, |(_, distance)| *distance)
}

pub fn wide_view(group: &str) -> bool {
    view_distance(group) > VIEW_DISTANCE
}

pub fn settings(group: &str) -> String {
    let managed = if MANAGED_GROUPS.contains(&group) { server_settings::PROPERTIES } else { "" };
    let filtered = if FILTERED_GROUPS.contains(&group) { text_filter::SETTINGS } else { "" };
    format!("{}|{:?}|{managed}|{filtered}", view_distance(group), group_setting(group).map(|(_, properties, files)| (properties, files)))
}
type GroupSetting = (&'static str, &'static str, &'static [(&'static str, &'static str)]);
const GROUP_SETTINGS: [GroupSetting; 17] = [
    (wild_mobs::PROTECTOR_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::TRADER_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::SIEGE_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::NOISE_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::NOISE_TICKS_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::NETHER_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (wild_mobs::END_SPAWNING_GROUP, wild_mobs::FAR_SPAWNING_PROPERTIES, &[]),
    (registry_tags::GROUP, "", registry_tags::FILES),
    (configuration_tasks::GROUP, configuration_tasks::PROPERTIES, configuration_tasks::FILES),
    (broken_stats::GROUP, "", broken_stats::FILES),
    (startup_properties::GROUP, startup_properties::PROPERTIES, &[]),
    (tick_kick::GROUP, tick_kick::PROPERTIES, &[]),
    (connection_ids::LISTED_GROUP, connection_ids::LISTED_PROPERTIES, &[]),
    (connection_ids::SEPARATORS_GROUP, connection_ids::SEPARATORS_PROPERTIES, &[]),
    (wild_mobs::GIFT_GROUP, wild_mobs::GIFT_PROPERTIES, &[]),
    (custom_trials::GROUP, custom_trials::PROPERTIES, &[]),
    (trial_spawners::GROUP, trial_spawners::PROPERTIES, &[]),
];

const MANAGED_GROUPS: [&str; 1] = [server_settings::GROUP];
const REJECTING_GROUPS: [&str; 2] = [connection_ids::LISTED_GROUP, connection_ids::SEPARATORS_GROUP];
const DONE: &str = "]: Done (";
const FILTERED_GROUPS: [&str; 1] = [text_filter::GROUP];
static MANAGEMENT_PORTS: Mutex<Vec<(u16, u16)>> = Mutex::new(Vec::new());

pub fn management_port(server: SocketAddr) -> u16 {
    let ports = MANAGEMENT_PORTS.lock().expect("no port request panicked");
    ports.iter().find(|(game, _)| *game == server.port()).map(|(_, management)| *management).expect("the group runs a management server")
}

fn management_properties(port: u16, group: &str) -> String {
    if !MANAGED_GROUPS.contains(&group) {
        return String::new();
    }
    let management = free_port();
    MANAGEMENT_PORTS.lock().expect("no port request panicked").push((port, management));
    format!("{}management-server-port={management}
", server_settings::PROPERTIES)
}

fn group_setting(group: &str) -> Option<&'static GroupSetting> {
    GROUP_SETTINGS.iter().find(|(name, _, _)| *name == group)
}

fn filter_properties(services: &str, group: &str) -> String {
    if !FILTERED_GROUPS.contains(&group) {
        return String::new();
    }
    format!("text-filtering-config={{\"apiServer\":\"{services}\",{}}}\n", text_filter::SETTINGS)
}

fn status_properties(port: u16, mode: Mode, group: &str, services: &str) -> String {
    format!(
        concat!(
            "server-ip=127.0.0.1\n",
            "server-port={port}\n",
            "{mode}",
            "motd=\\u00a7bParity \"test\" \\\\ <&> \\u2028\\u0001 caf\\u00e9 \\uD83D\\uDE00\n",
            "max-players=7\n",
            "level-type=minecraft:flat\n",
            "generate-structures=false\n",
            "sync-chunk-writes=false\n",
            "pause-when-empty-seconds=0\n",
            "view-distance={view}\n",
            "{extra}",
            "{management}",
            "{filter}",
        ),
        port = port,
        mode = mode.properties(),
        view = view_distance(group),
        extra = group_setting(group).map_or("", |(_, properties, _)| properties),
        management = management_properties(port, group),
        filter = filter_properties(services, group),
    )
}

pub struct Setup<'a> {
    pub mode: Mode,
    pub world: &'a Path,
    pub saved_players: &'a [&'a returning::SavedPlayer],
    pub whitelisted: &'a [&'a str],
    pub key: &'a MojangKey,
}

fn prepare(dir: &Path, port: u16, setup: &Setup, group: &str, services: &str) {
    world::copy_world(setup.world, &dir.join("world"));
    returning::place(&dir.join("world"), setup.saved_players);
    fs::write(dir.join("server.properties"), status_properties(port, setup.mode, group, services)).expect("writable");
    fs::write(dir.join("eula.txt"), "eula=true\n").expect("writable");
    players::write_inputs(dir, setup.whitelisted);
    for (path, text) in group_setting(group).map_or(&[][..], |(_, _, files)| files) {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("writable");
        }
        fs::write(target, text).expect("writable");
    }
}


pub struct Side {
    pub dir: PathBuf,
    pub address: SocketAddr,
    pub services: MockServices,
    process: Option<Running>,
}

impl Side {
    fn start(name: &str, setup: &Setup, vanilla: bool, speed: u32) -> Side {
        let side = if vanilla { "vanilla" } else { "ours" };
        let dir = scratch_dir(&format!("{name}-{side}"));
        let port = free_port();
        let services = MockServices::start(setup.key);
        prepare(&dir, port, setup, name, &services.base);
        datapacks::install(name, &dir.join("world"));
        light::prepare_world(name, &dir.join("world"));
        demo::prepare_world(name, &dir.join("world"));
        hardcore::prepare_world(name, &dir.join("world"));
        let seeded = wild_mobs::seeded(name);
        let command = if vanilla {
            let mut jvm_args = vec![format!("{DISCOVERY_PROPERTY}{}", services.discovery_url)];
            if seeded {
                let options = if std::env::var_os(GOAL_TRACE_VARIABLE).is_some() { "=goals" } else { "" };
                jvm_args.push(format!("-javaagent:{}{options}", seeded_entities_agent(MANIFEST_DIR).display()));
            }
            vanilla_server_with(MANIFEST_DIR, &dir, &jvm_args, demo::arguments(name))
        } else {
            let mut command = ours(&dir, demo::arguments(name));
            command.env(DISCOVERY_VARIABLE, &services.discovery_url);
            if seeded {
                command.env(SEEDED_VARIABLE, "1");
            }
            if speed > 1 {
                command.env(clock::SERVER_VARIABLE, speed.to_string());
            }
            command
        };
        let log = fs::File::create(dir.join(STDOUT_LOG)).expect("writable");
        let process = Some(Running(Arc::new(Mutex::new(
            dies_with_parent(command)
                .stdin(Stdio::piped())
                .stdout(log)
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap_or_else(|error| panic!("{side} server starts: {error}")),
        ))));
        Side {
            dir,
            address: SocketAddr::from(([127, 0, 0, 1], port)),
            services,
            process,
        }
    }

    fn taped(name: &str, setup: &Setup, tape: &Tape) -> Side {
        let dir = scratch_dir(&format!("{name}-vanilla"));
        world::copy_world(&tape.dir.join(TAPED_VANILLA), &dir);
        Side {
            dir,
            address: SocketAddr::from(([127, 0, 0, 1], free_port())),
            services: MockServices::start(setup.key),
            process: None,
        }
    }

    fn write_console(&mut self, input: &str) {
        let Some(process) = &self.process else {
            return;
        };
        let mut child = process.child();
        let stdin = child.stdin.as_mut().expect("servers read their console");
        stdin.write_all(input.as_bytes()).expect("the console accepts input");
        stdin.flush().expect("the console accepts input");
    }

    fn last_server_line(&self) -> Option<String> {
        self.process.as_ref()?;
        let log = fs::read_to_string(self.dir.join(STDOUT_LOG)).expect("the server log is readable");
        log.lines().rev().find(|line| line.contains(SERVER_THREAD)).map(str::to_owned)
    }

    fn server_lines(&self) -> Option<usize> {
        self.process.as_ref()?;
        Some(fs::read_to_string(self.dir.join(STDOUT_LOG))
            .expect("the server log is readable")
            .lines()
            .filter(|line| line.contains(SERVER_THREAD))
            .count())
    }

    fn wait_until_done(&self, what: &str) -> u64 {
        let started = Instant::now();
        while !fs::read_to_string(self.dir.join(STDOUT_LOG)).unwrap_or_default().lines().any(|line| line.contains(SERVER_THREAD) && line.contains(DONE)) {
            if let Some(status) = self.exit_status() {
                panic!("{what} exited with {status} before it started in {}:
{}", self.dir.display(), self.log_tail());
            }
            assert!(started.elapsed() < STARTUP_LIMIT, "{what} did not start in {}:
{}", self.dir.display(), self.log_tail());
            thread::sleep(PROBE_INTERVAL);
        }
        0
    }

    fn wait_until_ready(&self, what: &str, group: &str) -> u64 {
        if REJECTING_GROUPS.contains(&group) {
            return self.wait_until_done(what);
        }
        let started = Instant::now();
        let probe = send_frames(&[intention(PROTOCOL_VERSION, Intent::Status), status_request()]);
        let mut accepted = 0;
        loop {
            let reply = exchange(self.address, &probe, PROBE_WAIT);
            if !matches!(&reply, Err(error) if error.kind() == ErrorKind::ConnectionRefused) {
                accepted += 1;
            }
            if reply.is_ok_and(|reply| !reply.received.is_empty()) {
                return accepted;
            }
            if let Some(status) = self.exit_status() {
                panic!("{what} exited with {status} before it started in {}:
{}", self.dir.display(), self.log_tail());
            }
            assert!(
                started.elapsed() < STARTUP_LIMIT,
                "{what} did not start in {}:
{}",
                self.dir.display(),
                self.log_tail()
            );
            thread::sleep(PROBE_INTERVAL);
        }
    }

    fn exit_status(&self) -> Option<std::process::ExitStatus> {
        self.process.as_ref()?.child().try_wait().expect("the server can be polled")
    }

    fn log_tail(&self) -> String {
        let log = fs::read_to_string(self.dir.join(STDOUT_LOG)).unwrap_or_default();
        let lines: Vec<&str> = log.lines().collect();
        lines[lines.len().saturating_sub(STARTUP_TAIL)..].join("
")
    }

    fn stop(&mut self) {
        if self.process.as_ref().is_some_and(|process| process.child().try_wait().expect("the server can be polled").is_none()) {
            self.write_console("stop\n");
        }
        let started = Instant::now();
        let Some(process) = &self.process else {
            return;
        };
        while process.child().try_wait().expect("the server can be polled").is_none() {
            assert!(started.elapsed() < STOP_LIMIT, "{} did not stop", self.dir.display());
            thread::sleep(POLL);
        }
    }
}

pub struct Pair {
    pub vanilla: Side,
    pub ours: Side,
    pub noise: bool,
    pub compares_saved: bool,
    pub decorated: bool,
    pub unlit_chunks: Option<fn(&str, i32, i32) -> bool>,
    tape: Option<Arc<Tape>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reference {
    Live,
    Taped,
    TapedSlowly,
    Retaped,
}

impl Pair {
    pub fn start(name: &str, setup: &Setup, reference: Reference) -> Pair {
        let tape = (reference != Reference::Live).then(|| Tape::for_group(name, reference == Reference::Retaped)).flatten();
        let replaying = tape.as_ref().is_some_and(|tape| tape.replaying);
        let vanilla = match &tape {
            Some(tape) if replaying => Side::taped(name, setup, tape),
            _ => Side::start(name, setup, true, 1),
        };
        let speed = if replaying && reference != Reference::TapedSlowly { clock::replay_speed() } else { 1 };
        let ours = Side::start(name, setup, false, speed);
        clock::speed_up(ours.address, speed);
        if wild_mobs::exact_pitches(name) {
            EXACT_SERVERS.lock().expect("no exact server lookup panicked").extend([vanilla.address, ours.address]);
        }
        if wild_mobs::exact_items(name) {
            EXACT_ITEM_SERVERS.lock().expect("no exact item server lookup panicked").extend([vanilla.address, ours.address]);
        }
        if !replaying {
            record_probes(&vanilla.dir, vanilla.wait_until_ready("vanilla", name));
        }
        record_probes(&ours.dir, ours.wait_until_ready("our server", name));
        if let Some(tape) = tape.as_ref().filter(|_| !replaying) {
            copy_files(&vanilla.dir, &tape.dir.join(TAPED_STARTUP));
        }
        let tape = tape.map(|tape| tape.play(vanilla.address));
        Pair {
            vanilla,
            ours,
            noise: false,
            compares_saved: false,
            decorated: false,
            unlit_chunks: None,
            tape,
        }
    }

    pub fn stopper(&self) -> Stopper {
        Stopper([&self.vanilla, &self.ours].iter().filter_map(|side| side.process.as_ref()).map(|running| Arc::clone(&running.0)).collect())
    }

    pub fn replaying(&self) -> bool {
        self.tape.as_ref().is_some_and(|tape| tape.replaying)
    }

    pub fn remove_from_running_worlds(&self, relative: &str) {
        let running = if self.replaying() { vec![&self.ours] } else { vec![&self.vanilla, &self.ours] };
        for side in running {
            let _ = fs::remove_dir_all(side.dir.join(relative));
        }
    }

    pub fn vanilla_startup(&self) -> PathBuf {
        match &self.tape {
            Some(tape) => tape.dir.join(TAPED_STARTUP),
            None => self.vanilla.dir.clone(),
        }
    }

    pub fn rest(&self, wait: Duration) {
        clock::rest(self.ours.address, wait);
    }

    pub fn addresses(&self) -> (SocketAddr, SocketAddr) {
        (self.vanilla.address, self.ours.address)
    }

    pub fn run_console(&mut self, lines: &[&str]) {
        let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
        self.vanilla.write_console(&input);
        self.ours.write_console(&input);
    }

    pub fn run_console_answered(&mut self, lines: &[&str]) {
        let before = [self.vanilla.server_lines(), self.ours.server_lines()];
        self.run_console(lines);
        let started = Instant::now();
        while [self.vanilla.server_lines(), self.ours.server_lines()]
            .iter()
            .zip(before)
            .any(|(now, before)| now.zip(before).is_some_and(|(now, before)| now < before + lines.len()))
            && started.elapsed() < CONSOLE_LIMIT
        {
            thread::sleep(POLL);
        }
    }

    pub fn run_console_until(&mut self, line: &str, answer: &str) {
        let started = Instant::now();
        loop {
            self.run_console_answered(&[line]);
            let answered = |side: &Side| side.last_server_line().is_none_or(|last| last.contains(answer));
            if answered(&self.vanilla) && answered(&self.ours) {
                return;
            }
            assert!(
                started.elapsed() < CONSOLE_LIMIT,
                "{line} never answered {answer}; vanilla last said {:?}, ours {:?}",
                self.vanilla.last_server_line(),
                self.ours.last_server_line()
            );
            thread::sleep(POLL);
        }
    }

    pub fn finish(&mut self) -> Vec<String> {
        thread::scope(|scope| {
            scope.spawn(|| self.vanilla.stop());
            self.ours.stop();
        });
        let vanilla_requests = self.vanilla_requests();
        let (vanilla, ours) = (&self.vanilla.dir, &self.ours.dir);
        if self.noise {
            let view = if self.decorated { regions::View::Decorated } else { regions::View::Generated };
            let mut failures = regions::compare(vanilla, ours, view, self.unlit_chunks);
            if self.compares_saved {
                failures.extend(saved::compare(vanilla, ours));
            }
            return failures;
        }
        let mut failures = saved::compare(vanilla, ours);
        failures.extend(entity_files::compare(vanilla, ours));
        failures.extend(regions::compare(vanilla, ours, regions::View::Saved, self.unlit_chunks));
        failures.extend(players::compare_final_files(vanilla, ours));
        failures.extend(console::compare(vanilla, ours));
        failures.extend(super::debug_trace::compare_traces(vanilla, ours));
        failures.extend(services::compare_requests(&vanilla_requests, &self.ours.services.requests()));
        failures
    }

    fn vanilla_requests(&self) -> Vec<String> {
        let Some(tape) = &self.tape else {
            return self.vanilla.services.requests();
        };
        Tape::stop(self.vanilla.address);
        let file = tape.dir.join(TAPED_REQUESTS);
        if tape.replaying {
            let text = fs::read_to_string(&file).expect("the tape holds the service requests");
            return serde_json::from_str(&text).expect("the tape holds the service requests");
        }
        let requests = self.vanilla.services.requests();
        fs::write(&file, serde_json::to_string(&requests).expect("requests serialize")).expect("the tape is writable");
        world::copy_world(&self.vanilla.dir, &tape.dir.join(TAPED_VANILLA));
        tape.complete();
        requests
    }
}

fn copy_files(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the tape folder can be created");
    for entry in fs::read_dir(from).expect("the server folder is readable").flatten() {
        if entry.path().is_file() {
            fs::copy(entry.path(), to.join(entry.file_name())).expect("server files can be copied");
        }
    }
}
