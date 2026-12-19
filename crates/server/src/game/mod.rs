mod advancement_rewards;
mod auth;
mod skins;
mod problems;
pub(crate) mod value_input;
mod attacking;
mod limbs;
mod part_attacks;
mod world_setup;
mod status_refresh;
mod beacon;
mod perf_report;
mod debug_report;
mod system_details;
mod gametest;
mod between_ticks;
mod block_drops;
mod boat_placing;
mod view_pickables;
mod kinetic;
mod lance;
mod mob_stabbing;
mod boat_pushing;
mod crowding;
mod boating;
mod controlled_knockback;
mod chest_vehicles;
mod steeds;
mod peers;
mod perching;
mod pushee_cache;
mod thrown_pickups;
mod merchant_menus;
mod mount_menus;
mod entity_collisions;
mod blocks;
mod bells;
mod block_edits;
mod books;
mod boss_bars;
mod chat;
mod chunks;
mod client_debug;
mod clocks;
mod combat_rules;
mod fall_blocks;
mod falling_hurts;
mod fall_rules;
mod effect_rules;
mod freezing;
mod enchanted;
mod enchanted_disk;
mod enchanted_blocks;
pub(crate) mod enchanted_conditions;
mod enchanted_effects;
mod digging;
mod enchanted_hits;
mod enchanted_particle;
mod enchanted_world;
mod mace;
mod events;
mod end_travel;
mod dragon_breath;
mod dragon_fight;
mod dragon_respawn;
mod entity_portals;
mod commands;
mod command_blocks;
mod command_editing;
mod structure_blocks;
mod test_instance_blocks;
mod templates;
mod conduits;
mod creaking_hearts;
mod geysers;
mod push_up;
mod piston_pushes;
mod shulker_pushes;
mod compass;
pub(crate) mod component;
mod configuration;
mod connection_tick;
mod crafter;
mod debug;
mod crystal_placing;
mod cushion_placing;
mod containers;
mod deaths;
mod undelivered;
mod difficulty;
mod loot_facts;
mod loot_trap;
mod loot_texts;
mod looking_at;
mod dimensions;
mod dueling;
mod dispensing;
mod dispensing_tools;
mod ominous_items;
pub(crate) mod entities;
mod entity_placing;
mod spawn_eggs;
mod special_dates;
mod entity_use;
mod explosion;
mod fishing;
mod filtering;
mod followups;
mod framed_maps;
mod framing;
mod functions;
mod inside;
mod interaction;
mod item_display;
mod keep_alive;
mod leash_use;
mod leashing;
mod leaving;
mod level_tick;
mod light;
mod login;
mod management;
mod view_distances;
mod hopper_carts;
mod host;
mod minecart_placing;
mod minecarts;
mod mounting;
mod ghast_riders;
mod overload;
mod packs;
mod play;
pub(crate) mod raids;
pub mod portal_process;
mod player_files;
mod prepare_spawn;
mod profile_cache;
mod profile_resolver;
mod pretty_nbt;
mod respawning;
mod root_vehicle;
mod random_teleport;
mod random_ticks;
mod rate_limit;
mod rule_changes;
mod saving;
mod scoreboard;
mod shared;
mod sleepers;
mod sounds;
mod spawning;
mod spectating;
mod spectator_menu;
mod tag_queries;
mod stacked;
mod steering;
mod stabbing;
mod struck_draws;
mod sweeping;
mod text;
use text::Text;
mod shriekers;
mod signs;
mod tick;
mod tick_rate;
mod profile_report;
mod profiler;
mod metrics;
mod tick_times;
mod usage;
mod tracking;
mod weather;

use crate::outbox::Outbox;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use crate::clock::Moment;

use calcite_protocol::Component;


use crate::crash_report::Crash;
use crate::log;
use crate::messages::{Command, ConnectionId, Event};
use crate::wake::Wake;
use crate::world::saved_reads::{MINECRAFT, load_saved, read_saved};
use crate::world::Relayed;

const CLOSED_CHANNEL: &str = "io.netty.channel.StacklessClosedChannelException";
use boss_bars::BossBars;
use undelivered::SystemChat;
use configuration::{ConfigurationListener, Joining};
use login::LoginListener;
use play::PlayListener;
use scoreboard::{Scoreboard, ScoreboardFile};
use tick_times::TickTimes;
use tracking::Sightlines;
use value_input::Input;

pub use saving::Unstarted;
pub use shared::{Settings, Shared, Startup};
pub use host::{Host, owner_focus};

pub fn generation_hooks() -> crate::world::GenerationHooks {
    crate::world::GenerationHooks {
        finalize: entities::finalize_structure_entity,
        create: entities::create_structure_entity,
        spawn_original: spawning::spawn_original_mobs,
        spawn_debug: spawning::spawn_debug_entities,
    }
}
pub use spawning::check as check_spawning;
pub use functions::WORKER_THREAD;
pub(crate) use problems::Problems;
pub(crate) use play::Effects;
pub use packs::{LOAD_FAILED, LoadedResources, PACKS, Packs, StartupPacks, failure_with, load_startup_registries, load_startup_resources, select_startup_packs};
pub use player_files::create_player_folder;
pub use gametest::{HeadlessRun, Reporter};
pub(crate) use commands::{check_loot_path, copy_custom_data, stored_number};
pub use commands::set_extensions;

const TIME_SYNC_INTERVAL: u64 = 20;
const SPAWN_LOGGER: &str = "net.minecraft.server.network.config.PrepareSpawnTask";
const SPAWN_ENTITY_RADIUS: i32 = 3;
const LATENCY_BROADCAST_TICKS: u32 = 600;

enum Listener {
    Login(LoginListener),
    Configuration(Box<ConfigurationListener>),
    Play(Box<PlayListener>),
    Gone,
}

struct Peer {
    address: SocketAddr,
    transferred: bool,
    commands: Outbox,
    link: Arc<crate::messages::Link>,
    rate: rate_limit::PacketRate,
    listener: Listener,
    closing: Option<Closing>,
    stamp: u64,
}

enum Closing {
    Kicked(Component),
    Removed(Component),
    Lost(Component),
    Handled,
}

pub struct Game {
    events: Receiver<Event>,
    wake: Wake,
    queued: VecDeque<Event>,
    tasks: VecDeque<between_ticks::ServerTask>,
    loot_trap: loot_trap::LootTrap,
    open: Arc<AtomicUsize>,
    peers: peers::Peers,
    pushee_cache: pushee_cache::PusheeCache,
    joined: Vec<ConnectionId>,
    delisted: Option<ConnectionId>,
    arriving: Option<(usize, i32)>,
    departed_cart: Option<spawning::DepartedCart>,
    spawning_item: Option<calcite_items::ItemStack>,
    shared: Shared,
    tick_count: u64,
    chunks_ticked: bool,
    debug: debug::Debug,
    empty_ticks: i32,
    gui_ticks: u32,
    status_refresh: status_refresh::StatusRefresh,
    tick_times: TickTimes,
    profiler: profiler::Profiler,
    latency_broadcast_in: u32,
    ticks_until_autosave: i32,
    stopping: bool,
    no_save: bool,
    console_input: Vec<String>,
    command_output: command_blocks::CommandOutput,
    trace: std::cell::RefCell<Option<commands::Tracer>>,
    profiles: profile_resolver::ProfileResolver,
    debug_profiler: Option<commands::DebugProfiler>,
    perf: Option<commands::PerfRecorder>,
    jfr: Option<commands::JfrRecording>,
    jfr_recordings: i64,
    rcon_output: std::cell::RefCell<String>,
    filtering: filtering::Filtering,
    scoreboard: Scoreboard,
    scoreboard_file: ScoreboardFile,
    boss_bars: BossBars,
    sights: Vec<Sightlines>,
    sleep_status: Vec<sleepers::SleepStatus>,
    entities: Vec<entities::Entities>,
    packs: packs::Packs,
    functions: functions::Functions,
    scheduled: functions::TimerQueue,
    reentrant: commands::Reentrant,
    custom_spawners: spawning::CustomSpawners,
    game_tests: gametest::GameTests,
    usage: Option<crate::usage_stats::UsageStats>,
    auth: Option<auth::Auth>,
    skins: Option<skins::Skins>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Clean,
    Failed,
}

impl Game {
    pub fn new(events: Receiver<Event>, wake: Wake, open: Arc<AtomicUsize>, shared: Shared, (packs, resources): (packs::Packs, LoadedResources)) -> Result<Game, String> {
        LazyLock::force(&packs::PACKS);
        let mut scoreboard = Scoreboard::mirrored(shared.world.loot.scores.clone());
        let folder = shared.world.dir.join(saving::SAVED_DATA_FOLDER);
        let stored_scoreboard = read_saved(log::SERVER_THREAD, &folder, MINECRAFT, scoreboard::SCOREBOARD_FILE);
        let scoreboard_file = ScoreboardFile::load(stored_scoreboard.as_ref(), &mut scoreboard);
        let boss_bars = load_saved(log::SERVER_THREAD, &folder, boss_bars::BOSS_BARS_FILE, BossBars::load);
        let sights = shared.world.levels.iter().map(|_| Sightlines::new()).collect();
        let sleep_status = shared.world.levels.iter().map(|_| sleepers::SleepStatus::default()).collect();
        let entities = shared.world.levels.iter().map(|_| entities::Entities::sectioned()).collect();
        let scheduled = load_saved(log::SERVER_THREAD, &folder, functions::SCHEDULED_FILE, functions::TimerQueue::load);
        let profiles = profile_resolver::ProfileResolver::new(shared.settings.profile_cache_idle, shared.settings.profile_cache_size);
        let auth = auth::Auth::open(&shared.properties);
        let skins = shared.properties.skin_enabled.then(|| skins::Skins::open(&shared.properties));
        let mut game = Game {
            events,
            wake,
            queued: VecDeque::new(),
            tasks: VecDeque::new(),
            loot_trap: loot_trap::LootTrap::default(),
            open,
            peers: peers::Peers::default(),
            pushee_cache: pushee_cache::PusheeCache::default(),
            joined: Vec::new(),
            delisted: None,
            arriving: None,
            departed_cart: None,
            spawning_item: None,
            ticks_until_autosave: shared.settings.first_autosave_ticks,
            shared,
            tick_count: 0,
            chunks_ticked: false,
            debug: debug::Debug::default(),
            empty_ticks: 0,
            gui_ticks: 0,
            status_refresh: status_refresh::StatusRefresh::default(),
            tick_times: TickTimes::default(),
            profiler: profiler::Profiler::from_environment(),
            latency_broadcast_in: 0,
            stopping: false,
            no_save: false,
            console_input: Vec::new(),
            command_output: command_blocks::CommandOutput::default(),
            trace: std::cell::RefCell::new(None),
            profiles,
            debug_profiler: None,
            perf: None,
            jfr: None,
            jfr_recordings: 0,
            rcon_output: std::cell::RefCell::default(),
            filtering: filtering::Filtering::default(),
            scoreboard,
            scoreboard_file,
            boss_bars,
            sights,
            sleep_status,
            entities,
            packs,
            functions: functions::Functions::new(functions::FunctionLibrary::default()),
            scheduled,
            reentrant: Vec::new(),
            custom_spawners: spawning::CustomSpawners::new(),
            game_tests: gametest::GameTests::default(),
            usage: crate::usage_stats::UsageStats::start(),
            auth,
            skins,
        };
        game.shared.world.rules.set_features(&game.packs.features.names());
        let redstone_experiments = game.packs.features.intersects(packs::Features::from_names([crate::world::redstone::EXPERIMENT]).0);
        for level in &mut game.shared.world.levels {
            level.set_redstone_experiments(redstone_experiments);
        }
        game.install_resources(resources);
        game.prepare_world();
        Ok(game)
    }

    pub fn run(mut self, reports: &crate::crash_report::CrashReports) -> Stop {
        self.wake.bind_current();
        crate::outbox::mark_game_thread();
        let started = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.apply_announce_player_achievements();
            self.init_headless();
            if !self.is_headless() {
                self.save_after_startup();
            }
            self.report_ready();
            self.shared.notifier.notify("server/started", None);
            if let Some(error) = self.shared.icon_error.take() {
                log::error(&error);
            }
            self.tick_loop();
        }));
        let mut relayed = None;
        if let Err(panic) = started {
            let panic = match panic.downcast::<Relayed>() {
                Ok(worker) => {
                    let crash = Crash::of(worker.0.as_ref());
                    relayed = Some(crash.trace());
                    crash
                }
                Err(panic) => Crash::of(panic.as_ref()),
            };
            let report = reports.server_panic(&panic, &self.system_report());
            self.crash_headless(&report);
        }
        self.shared.tick_clock.stopped();
        if let Some(trace) = relayed {
            self.stop_after_worker_crash(&trace);
            return Stop::Failed;
        }
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.stop())) {
            log::error(&format!("Exception stopping the server\n{}", Crash::of(panic.as_ref()).trace()));
            self.exit_headless();
            return Stop::Failed;
        }
        self.exit_headless();
        Stop::Clean
    }

    fn tick_loop(&mut self) {
        let mut next_tick = Moment::now();
        let mut last_overload_warning: Option<Moment> = None;
        loop {
            let sprinting = self.sprint_this_tick();
            let tick_nanos = if sprinting { 0 } else { self.shared.tick_rate.nanos_per_tick() };
            if sprinting {
                next_tick = Moment::now();
                last_overload_warning = Some(next_tick);
            } else {
                overload::catch_up(&mut next_tick, &mut last_overload_warning, tick_nanos);
                next_tick += Duration::from_nanos(tick_nanos);
            }
            self.shared.tick_clock.set_next_tick(next_tick, self.shared.tick_rate.millis_per_tick());
            self.start_delayed_profiler();
            self.start_perf_tick();
            self.profiler.start_tick();
            self.profiler.push("tick");
            self.update_chunks();
            self.profiler.push("scheduledPacketProcessing");
            self.process_queued_packets();
            self.profiler.pop();
            self.shared.world.update_light();
            let tick_started = Moment::now();
            self.tick();
            self.tick_headless();
            self.debug.tick_time.tick_method_ran(tick_started);
            self.profiler.pop();
            if self.stopping {
                return;
            }
            self.profiler.push("nextTickWait");
            self.debug.tick_time.start_tasks();
            self.wait_until_next_tick(next_tick, tick_nanos, sprinting);
            self.debug.tick_time.finish_tasks();
            if sprinting {
                self.shared.tick_rate.end_sprint_tick();
            }
            self.profiler.pop();
            self.log_full_tick_time();
            self.profiler.end_tick();
            self.end_perf_tick();
            self.update_tick_time_logging();
            self.report_usage();
            if !self.shared.ready {
                self.shared.ready = true;
                self.publish_management_status();
            }
        }
    }

    fn join(&mut self, id: ConnectionId, joining: Joining, now: u64) {
        let in_game: Vec<ConnectionId> = self.in_game().map(|(other, _)| other).collect();
        let duplicate = in_game.iter().any(|other| {
            matches!(&self.peers[other].listener, Listener::Play(player) if player.profile.id == joining.profile.id)
        });
        if duplicate {
            self.disconnect(id, translatable("multiplayer.disconnect.duplicate_login"));
            return;
        }
        let Peer { address, transferred, .. } = self.peers[&id];
        let in_game_ids: Vec<u128> = self.in_game().map(|(_, player)| player.profile.id).collect();
        match self.shared.players.can_login(address, &joining.profile, &in_game_ids, self.shared.properties.white_list) {
            Ok(None) => {}
            Ok(Some(reason)) => {
                self.disconnect(id, reason);
                return;
            }
            Err(exception) => {
                log::error(&format!("Couldn't place player in world
{exception}"));
                self.disconnect(id, translatable("multiplayer.disconnect.invalid_player_data"));
                return;
            }
        }
        let [x, _, z] = joining.spawn.position.map(|axis| axis.floor() as i32);
        self.wait_for_entities(joining.spawn.level, (x >> 4, z >> 4), SPAWN_ENTITY_RADIUS);
        let entity_id = self.shared.next_entity_id();
        let joining_auth = self.auth_join(&joining.profile.name, address);
        let (skin, skin_fetch) = self.skins_join(id, &joining.profile);
        let others: Vec<_> = in_game
            .iter()
            .filter_map(|other| match &self.peers[other].listener {
                Listener::Play(player) => Some(player.entry()),
                _ => None,
            })
            .collect();
        let commands = self.peers[&id].commands.clone();
        let problems = joining.spawn.saved.as_ref().map(|saved| saved.problems.clone()).unwrap_or_default();
        let attached = joining.spawn.saved.as_ref().map(|saved| saved.attached.clone()).unwrap_or_default();
        let placed = play::place_new_player(
            joining,
            play::Newcomer { connection: id, address, entity_id, transferred, authenticated: joining_auth.authenticated, skin },
            play::Present {
                others: &others,
                scoreboard: &self.scoreboard,
            },
            now,
            &commands,
            &mut self.shared,
        );
        drop(others);
        self.send_system_message(&placed.joined);
        for other in &in_game {
            send(&self.peers[other].commands, placed.own_info.clone());
        }
        self.shared.world.loot.scores.name_player(placed.player.profile.id, &placed.player.profile.name);
        if let Some(peer) = self.peers.get_mut(&id) {
            peer.listener = Listener::Play(Box::new(placed.player));
            self.joined.push(id);
        }
        if !joining_auth.authenticated {
            let prompt = if joining_auth.registered {
                "Please log in with /login <password>".to_owned()
            } else {
                "Please register with /register <password> <password>".to_owned()
            };
            self.tell_player(id, &Text::literal(&prompt).into_tag());
        }
        if let Some(name) = skin_fetch {
            self.skin_request(id, &name);
        }
        self.filter_joined(id);
        if let Some(uuid) = self.player(id).map(PlayListener::uuid) {
            self.rebind_kill_credits(uuid);
        }
        self.start_tracking(id);
        if let Some(level) = self.player(id).map(PlayListener::level_index) {
            self.update_sleepers(level);
        }
        let announcements = match self.peers.get_mut(&id) {
            Some(Peer {
                listener: Listener::Play(player),
                commands,
                ..
            }) => player.finish_placing(commands, &self.shared, &self.scoreboard, &mut self.boss_bars, id),
            _ => Vec::new(),
        };
        self.announce(id, &announcements);
        if let Some(player) = self.player(id) {
            let notice = crate::management::dto::player(player.profile.id, &player.profile.name);
            self.shared.notifier.notify("players/joined", Some(notice));
        }
        let described = self.player(id).map(|player| player.described(&self.shared)).unwrap_or_default();
        let mut tree = Problems::new(&described);
        for problem in problems {
            tree.report(problem);
        }
        let mut saved = Input::new(&attached, &mut tree);
        self.load_pearls(&mut saved);
        self.load_parent_vehicle(id, &mut saved);
        entities::report_problems(SPAWN_LOGGER, &tree);
    }

    fn send_system_chat(&self, id: ConnectionId, chat: &SystemChat) {
        let Some(peer) = self.peers.get(&id) else {
            return;
        };
        let accepts_chat = matches!(&peer.listener, Listener::Play(player) if player.accepts_system_chat());
        if peer.closing.is_some() {
            if accepts_chat {
                log::warn_from(&log::network_thread(id), &crate::messages::undelivered(undelivered::SYSTEM_CHAT, CLOSED_CHANNEL));
            }
            return;
        }
        let _ = peer.commands.send(chat.command(accepts_chat));
    }

    fn player(&self, id: ConnectionId) -> Option<&PlayListener> {
        match &self.peers.get(&id)?.listener {
            Listener::Play(player) => Some(player.as_ref()),
            _ => None,
        }
    }

    fn player_mut(&mut self, id: ConnectionId) -> Option<&mut PlayListener> {
        match &mut self.peers.get_mut(&id)?.listener {
            Listener::Play(player) => Some(player.as_mut()),
            _ => None,
        }
    }

    fn in_game(&self) -> impl Iterator<Item = (ConnectionId, &PlayListener)> {
        self.joined
            .iter()
            .filter_map(|id| match &self.peers.get(id)?.listener {
                Listener::Play(player) => Some((*id, player.as_ref())),
                _ => None,
            })
    }

    fn broadcast(&self, packet: &[u8]) {
        for (id, _) in self.in_game() {
            send(&self.peers[&id].commands, packet.to_vec());
        }
    }

    fn broadcast_in_level(&self, level: usize, packet: &[u8]) {
        for (id, player) in self.in_game() {
            if player.level_index() == level {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }
}

fn send(commands: &Outbox, packet: Vec<u8>) {
    let _ = commands.send(Command::Send(packet));
}

fn translatable(key: &'static str) -> Component {
    Component::translatable(key, Vec::new())
}

pub(crate) fn problem_tree(element: &str, problems: &[String]) -> String {
    let mut tree = Problems::new(element);
    for problem in problems {
        tree.report(problem.clone());
    }
    tree.tree()
}
