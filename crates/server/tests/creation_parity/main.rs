mod bonus;
mod corner_constraints;
mod crash;
mod debug_world;
mod folders;
mod frozen_debug;
mod game_test_server;
#[path = "../common/keystore.rs"]
mod keystore;
mod launch;
mod links;
mod old_lists;
mod oversized_chunks;
mod registries;
mod startup;
mod state_providers;
mod structure_refs;
mod unfinished_starts;
mod unloaded_features;
mod unloaded_pieces;
#[path = "../network_parity/regions.rs"]
mod regions;
#[path = "../network_parity/saved.rs"]
mod saved;
#[allow(dead_code)]
#[path = "../network_parity/services.rs"]
mod services;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::thread;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use calcite_nbt::{Accounter, Compound, Tag, read_named, write_named};
use calcite_parity::{scratch_dir, vanilla_server_with};

use services::{MOJANG_KEY, MockServices};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const BASE_PROPERTIES: &str = "online-mode=false\nserver-ip=127.0.0.1\nserver-port=0\nsync-chunk-writes=false\n";
const PACK_META: &str = r#"{"pack":{"description":"Overworld","min_format":121,"max_format":121}}"#;
const PACK_OVERWORLD: &str = r#"{"type":"minecraft:overworld","generator":{"type":"minecraft:flat","settings":{"biome":"minecraft:plains","layers":[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:stone","height":3}],"features":false,"lakes":false,"structure_overrides":[]}}}"#;
const WORLD_GEN_SETTINGS: &str = "world/data/minecraft/world_gen_settings.dat";
const OLD_LOG_SEED: &str = "old log";
const OLD_LOG_DATE: &str = "2026-11-10";
const OLD_LOG_SECONDS: u64 = 1_794_312_000;
const LEVEL_BACKUP: &str = "world/level.dat_old";
const LEVEL_MASKED: [&str; 2] = ["LastPlayed", "Time"];
const WORLD_CLOCKS: &str = "world/data/minecraft/world_clocks.dat";
const MAX_PAIRS: usize = 2;
const PID_FILE: &str = "pid.txt";
const DATE_LINE: usize = 1;
const SECRET_KEY: &str = "management-server-secret=";
const UNIVERSE: &str = "uni";
const UNIVERSE_WORLD: &str = "other";
const DISCOVERY_PROPERTY: &str = "-Dminecraft.api.discovery.host=";
const DISCOVERY_VARIABLE: &str = "MINECRAFT_API_DISCOVERY_HOST";
static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();
static HELD_LOCKS: Mutex<Vec<fs::File>> = Mutex::new(Vec::new());

struct Case {
    name: &'static str,
    properties: &'static str,
    args: &'static [&'static str],
    chunks: bool,
    starts: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Vanilla {
    Taped,
    Live,
    Served,
}

struct Slot;

impl Slot {
    fn take() -> Slot {
        let mut running = RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while *running >= MAX_PAIRS {
            running = FREED.wait(running).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *running += 1;
        Slot
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) -= 1;
        FREED.notify_one();
    }
}

fn run(case: &Case) {
    run_prepared(case, |_| {});
}

fn run_prepared(case: &Case, extra: fn(&Path)) {
    let threads: &[&[&str]] = if case.starts { &startup::ALL_THREADS } else { &startup::MAIN_THREAD };
    run_compared(case, extra, threads);
}

fn run_compared(case: &Case, extra: fn(&Path), threads: &[&[&str]]) {
    run_checked(case, extra, threads, |_, _| Vec::new());
}

fn run_checked(case: &Case, extra: fn(&Path), threads: &[&[&str]], check: fn(&Path, &Path) -> Vec<String>) {
    run_against(case, extra, threads, check, Vanilla::Taped);
}

fn run_against(case: &Case, extra: fn(&Path), threads: &[&[&str]], check: fn(&Path, &Path) -> Vec<String>, vanilla: Vanilla) {
    let _slot = Slot::take();
    let vanilla_dir = scratch_dir(&format!("creation-{}-vanilla", case.name));
    let our_dir = scratch_dir(&format!("creation-{}-ours", case.name));
    let properties = format!("{BASE_PROPERTIES}{}", case.properties);
    let mut args = vec!["nogui"];
    args.extend(case.args);
    launch::prepare(&vanilla_dir, &properties);
    launch::prepare(&our_dir, &properties);
    extra(&vanilla_dir);
    extra(&our_dir);
    let services = (vanilla == Vanilla::Served).then(|| (MockServices::start(&MOJANG_KEY), MockServices::start(&MOJANG_KEY)));
    let mut ours = launch::ours(&our_dir, &args);
    if let Some((_, mine)) = &services {
        ours.env(DISCOVERY_VARIABLE, &mine.discovery_url);
    }
    thread::scope(|scope| {
        scope.spawn(|| match (vanilla, &services) {
            (Vanilla::Taped, _) => {
                launch::vanilla_start_and_stop(&vanilla_dir, &args, case.starts, String::new);
            }
            (_, Some((theirs, _))) => {
                let served = vanilla_server_with(MANIFEST_DIR, &vanilla_dir, &[format!("{DISCOVERY_PROPERTY}{}", theirs.discovery_url)], &args);
                launch::start_and_stop(served, &vanilla_dir, "vanilla", case.starts);
            }
            (_, None) => launch::start_and_stop(launch::vanilla(&vanilla_dir, &args), &vanilla_dir, "vanilla", case.starts),
        });
        scope.spawn(|| launch::start_and_stop(ours, &our_dir, "our server", case.starts));
    });
    settle_clocks(&vanilla_dir);
    settle_clocks(&our_dir);
    if bonus::has_bonus_chest(case.args) {
        bonus::forget_drops(&vanilla_dir);
        bonus::forget_drops(&our_dir);
    }
    let mut failures = startup::compare(&vanilla_dir, &our_dir, threads);
    failures.extend(check(&vanilla_dir, &our_dir));
    if let Some((theirs, mine)) = &services {
        failures.extend(services::compare_requests(&theirs.requests(), &mine.requests()));
    }
    if case.starts {
        failures.extend(compare_world_gen_settings(&vanilla_dir, &our_dir));
    }
    failures.extend(saved::compare(&vanilla_dir, &our_dir));
    failures.extend(compare_level_backup(&vanilla_dir, &our_dir));
    failures.extend(folders::compare(&vanilla_dir, &our_dir));
    if case.chunks {
        failures.extend(regions::compare(&vanilla_dir, &our_dir, regions::View::Generated, None));
    }
    if bonus::has_bonus_chest(case.args) {
        failures.extend(bonus::compare(&vanilla_dir, &our_dir));
    }
    assert!(failures.is_empty(), "{}: {} differences\n{}", case.name, failures.len(), failures.join("\n"));
}

fn settle_clocks(root: &Path) {
    edit_saved_data(&root.join(WORLD_CLOCKS), |data| {
        for (_, clock) in data.iter_mut() {
            if let Tag::Compound(clock) = clock {
                clock.insert("total_ticks".to_owned(), Tag::Long(0));
            }
        }
    });
}

pub fn edit_saved_data(path: &Path, edit: impl FnOnce(&mut Compound)) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let mut raw = Vec::new();
    GzDecoder::new(bytes.as_slice()).read_to_end(&mut raw).expect("saved data is gzip");
    let mut root_tag = read_named(&raw, &mut Accounter::unlimited()).expect("saved data is NBT");
    if let Some(Tag::Compound(data)) = root_tag.get_mut("data") {
        edit(data);
    }
    let mut written = Vec::new();
    write_named(&root_tag, &mut written);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&written).expect("gzip writes to memory");
    fs::write(path, encoder.finish().expect("gzip finishes")).expect("saved data is writable");
}

fn compare_world_gen_settings(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_dumped(vanilla, ours, WORLD_GEN_SETTINGS, &[])
}

fn compare_log_files(vanilla: &Path, ours: &Path) -> Vec<String> {
    let names = |root: &Path| {
        let mut names: Vec<String> = fs::read_dir(root.join("logs"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                match fs::read(entry.path()) {
                    Ok(bytes) if bytes.starts_with(OLD_LOG_SEED.as_bytes()) => format!("{name} holding {}", String::from_utf8_lossy(&bytes)),
                    _ => name,
                }
            })
            .collect();
        names.sort();
        names.join("\n") + "\n"
    };
    let (left, right) = (names(vanilla), names(ours));
    if left == right { Vec::new() } else { vec![saved::difference("logs", &left, &right)] }
}

fn compare_level_backup(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_dumped(vanilla, ours, LEVEL_BACKUP, &LEVEL_MASKED)
}

fn compare_dumped(vanilla: &Path, ours: &Path, file: &str, masked: &[&str]) -> Vec<String> {
    let read = |root: &Path| fs::read(root.join(file)).ok().map(|bytes| dumped(&bytes, masked));
    let (left, right) = (read(vanilla), read(ours));
    if left == right {
        return Vec::new();
    }
    let show = |side: Option<String>| side.unwrap_or_else(|| "no file\n".to_owned());
    vec![saved::difference(file, &show(left), &show(right))]
}

fn dumped(bytes: &[u8], masked: &[&str]) -> String {
    let mut raw = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut raw).expect("saved data is gzip");
    let tag = Tag::Compound(read_named(&raw, &mut Accounter::unlimited()).expect("saved data is NBT"));
    let mut out = String::new();
    saved::dump(&tag, "", 0, true, masked, &mut out);
    out
}

#[test]
fn normal_world() {
    run(&Case { name: "normal", properties: "level-seed=12345\n", args: &[], chunks: true, starts: true });
}

#[test]
fn large_biomes_world() {
    run(&Case { name: "large-biomes", properties: "level-seed=-8812345\nlevel-type=minecraft\\:large_biomes\n", args: &[], chunks: true, starts: true });
}

#[test]
fn amplified_world() {
    run(&Case { name: "amplified", properties: "level-seed=amplified seed\nlevel-type=amplified\n", args: &[], chunks: true, starts: true });
}

#[test]
fn single_biome_world() {
    run(&Case { name: "single-biome", properties: "level-seed=42\nlevel-type=single_biome_surface\ngenerate-structures=false\n", args: &[], chunks: true, starts: true });
}

#[test]
fn debug_world() {
    run(&Case { name: "debug", properties: "level-seed=1\nlevel-type=minecraft\\:debug_all_block_states\n", args: &[], chunks: true, starts: true });
}

#[test]
fn flat_worlds() {
    run(&Case { name: "flat", properties: "level-seed=7\nlevel-type=flat\nhardcore=true\n", args: &[], chunks: true, starts: true });
    run(&Case {
        name: "flat-custom",
        properties: "level-seed=7\nlevel-type=flat\ngenerator-settings={\"layers\":[{\"block\":\"stone\",\"height\":3},{\"block\":\"minecraft:nope\",\"height\":2}],\"biome\":\"desert\",\"lakes\":true}\n",
        args: &[],
        chunks: true,
        starts: true,
    });
    run(&Case { name: "default-type", properties: "level-seed=hello\nlevel-type=default\n", args: &[], chunks: false, starts: true });
}

#[test]
fn bonus_chest_world() {
    run(&Case { name: "bonus", properties: "level-seed=99\nlevel-type=flat\n", args: &["--bonusChest"], chunks: false, starts: true });
}

#[test]
fn shifted_spawn_world() {
    run(&Case { name: "shifted-spawn", properties: "level-seed=33626\n", args: &[], chunks: false, starts: true });
}

fn with_keystore(dir: &Path) {
    keystore::create_keystore(MANIFEST_DIR, dir);
}

#[test]
fn experiments_world() {
    run(&Case {
        name: "experiments",
        properties: "level-type=flat\nlevel-seed=3\ninitial-enabled-packs=vanilla,minecart_improvements,redstone_experiments,trade_rebalance\n",
        args: &[],
        chunks: false,
        starts: true,
    });
}

#[test]
fn management_startup_failures() {
    let enabled = "level-type=flat\nlevel-seed=3\nmanagement-server-enabled=true\n";
    let secret = "management-server-secret=ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmn\n";
    let cases: [(&str, String); 5] = [
        ("management-secret", format!("{enabled}management-server-secret=short\n")),
        ("management-port", format!("{enabled}{secret}management-server-port=70000\nmanagement-server-tls-enabled=false\n")),
        ("management-no-keystore", format!("{enabled}{secret}")),
        ("management-missing-keystore", format!("{enabled}{secret}management-server-tls-keystore=nope.p12\n")),
        ("management-wrong-password", format!("{enabled}{secret}management-server-tls-keystore={}\nmanagement-server-tls-keystore-password=wrong\n", keystore::KEYSTORE)),
    ];
    for (name, properties) in cases {
        let properties: &'static str = Box::leak(properties.into_boxed_str());
        run_against(&Case { name, properties, args: &[], chunks: false, starts: false }, with_keystore, &startup::MAIN_THREAD, |_, _| Vec::new(), Vanilla::Live);
    }
}

#[test]
fn startup_settings() {
    run(&Case {
        name: "pack-warnings",
        properties: "level-type=flat\nlevel-seed=3\nresource-pack=https://example.com/pack.zip\nresource-pack-hash=abc\nresource-pack-prompt={\"text\":\"Please\"}\nbug-report-link=ftp://example.com/bugs\n",
        args: &[],
        chunks: false,
        starts: true,
    });
    run(&Case {
        name: "pack-id",
        properties: "level-type=flat\nlevel-seed=3\nresource-pack=https://example.com/pack.zip\nresource-pack-sha1=0123456789abcdef0123456789abcdef01234567\nresource-pack-hash=abc\nresource-pack-id=not-a-uuid\nbug-report-link=example.com\n",
        args: &[],
        chunks: false,
        starts: true,
    });
    run(&Case {
        name: "safe-mode",
        properties: "level-type=flat\nlevel-seed=3\n",
        args: &["--safeMode"],
        chunks: false,
        starts: true,
    });
    run(&Case {
        name: "conduct-missing",
        properties: "level-type=flat\nlevel-seed=3\nenable-code-of-conduct=true\n",
        args: &[],
        chunks: false,
        starts: false,
    });
}

#[test]
fn demo_world() {
    run(&Case { name: "demo", properties: "level-seed=ignored\nlevel-type=flat\n", args: &["--demo"], chunks: false, starts: true });
}

#[test]
fn taken_port() {
    let holder = TcpListener::bind("127.0.0.1:0").expect("a free port exists");
    let port = holder.local_addr().expect("the listener has an address").port();
    let properties: &'static str = Box::leak(format!("level-type=flat
level-seed=3
server-port={port}
").into_boxed_str());
    run_against(&Case { name: "taken-port", properties, args: &[], chunks: false, starts: false }, |_| {}, &startup::ALL_THREADS, |_, _| Vec::new(), Vanilla::Live);
}

fn with_locked_world(dir: &Path) {
    fs::create_dir_all(dir.join("world")).expect("the scratch dir is writable");
    let lock = fs::File::create(dir.join("world/session.lock")).expect("the scratch dir is writable");
    rustix::fs::fcntl_lock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive).expect("a new lock file is free");
    HELD_LOCKS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(lock);
}

#[test]
fn locked_world() {
    run_against(&Case { name: "locked-world", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: false }, with_locked_world, &startup::MAIN_THREAD, |_, _| Vec::new(), Vanilla::Live);
}

fn start_both(dirs: &[PathBuf; 2], starts: bool) {
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_stop(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", starts));
        scope.spawn(|| launch::start_and_stop(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", starts));
    });
}

fn with_pack_overworld(dir: &Path) {
    let pack = dir.join("world/datapacks/overworld");
    fs::create_dir_all(pack.join("data/minecraft/dimension")).expect("the scratch dir is writable");
    fs::write(pack.join("pack.mcmeta"), PACK_META).expect("the scratch dir is writable");
    fs::write(pack.join("data/minecraft/dimension/overworld.json"), PACK_OVERWORLD).expect("the scratch dir is writable");
}

fn with_biomeless_pack_overworld(dir: &Path) {
    with_pack_overworld(dir);
    let stem = PACK_OVERWORLD.replace(r#""biome":"minecraft:plains","#, "");
    fs::write(dir.join("world/datapacks/overworld/data/minecraft/dimension/overworld.json"), stem).expect("the scratch dir is writable");
}

fn restart(name: &str, keeps_settings: bool) {
    restart_prepared(name, keeps_settings, keeps_settings, |_| {});
}

fn restart_prepared(name: &str, keeps_settings: bool, starts: bool, extra: fn(&Path)) {
    restart_edited(name, keeps_settings, starts, extra, |_| {});
}

fn restart_edited(name: &str, keeps_settings: bool, starts: bool, extra: fn(&Path), between: fn(&Path)) {
    let _slot = Slot::take();
    let dirs = [scratch_dir(&format!("creation-{name}-vanilla")), scratch_dir(&format!("creation-{name}-ours"))];
    let holder = TcpListener::bind("127.0.0.1:0").expect("a free port exists");
    let port = holder.local_addr().expect("the listener has an address").port();
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}level-type=flat\nlevel-seed=3\nserver-port={port}\n"));
        extra(dir);
    }
    start_both(&dirs, false);
    drop(holder);
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}level-type=flat\nlevel-seed=3\n"));
        if !keeps_settings {
            fs::remove_file(dir.join(WORLD_GEN_SETTINGS)).expect("the failed start saved its world gen settings");
        }
        between(dir);
    }
    start_both(&dirs, starts);
    settle_clocks(&dirs[0]);
    settle_clocks(&dirs[1]);
    let mut failures = startup::compare(&dirs[0], &dirs[1], &startup::ALL_THREADS);
    failures.extend(folders::compare(&dirs[0], &dirs[1]));
    failures.extend(saved::compare(&dirs[0], &dirs[1]));
    failures.extend(compare_level_backup(&dirs[0], &dirs[1]));
    failures.extend(compare_log_files(&dirs[0], &dirs[1]));
    if keeps_settings {
        failures.extend(compare_world_gen_settings(&dirs[0], &dirs[1]));
    }
    assert!(failures.is_empty(), "{name}: {} differences\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn restart_after_failed_start() {
    restart("restart", true);
}

#[test]
fn restart_with_hand_edited_world_gen_settings() {
    restart_edited("restart-edited", true, true, |_| {}, hand_edited_settings);
}

fn hand_edited_settings(dir: &Path) {
    edit_saved_data(&dir.join(WORLD_GEN_SETTINGS), |data| {
        data.insert("legacy_custom_options".to_owned(), Tag::String("{\"coordinateScale\":684.412}".to_owned()));
        let Some(Tag::Compound(dimensions)) = data.get_mut("dimensions") else {
            panic!("world gen settings hold dimensions");
        };
        let Some(Tag::Compound(overworld)) = dimensions.get_mut("minecraft:overworld") else {
            panic!("world gen settings hold the overworld");
        };
        overworld.insert("unknown_field".to_owned(), Tag::Byte(1));
        let Some(Tag::Compound(generator)) = overworld.get_mut("generator") else {
            panic!("the overworld has a generator");
        };
        generator.insert("unknown_generator_field".to_owned(), Tag::Int(7));
        let Some(Tag::Compound(settings)) = generator.get_mut("settings") else {
            panic!("the flat generator has settings");
        };
        settings.insert("structure_overrides".to_owned(), Tag::List(vec![Tag::String("villages".to_owned())]));
        for key in ["biome", "lakes", "features"] {
            settings.remove(key);
        }
    });
}

#[test]
fn restart_with_a_biomeless_pack_overworld() {
    restart_prepared("restart-biomeless-pack", true, true, with_biomeless_pack_overworld);
}

#[test]
fn restart_with_old_logs() {
    restart_prepared("restart-old-logs", true, true, with_old_logs);
}

fn with_old_logs(dir: &Path) {
    let logs = dir.join("logs");
    fs::create_dir_all(&logs).expect("the scratch dir is writable");
    for index in 1..=7 {
        fs::write(logs.join(format!("{OLD_LOG_DATE}-{index}.log.gz")), format!("{OLD_LOG_SEED} {index}")).expect("the scratch dir is writable");
    }
    let latest = logs.join("latest.log");
    fs::write(&latest, format!("{OLD_LOG_SEED} latest\n")).expect("the scratch dir is writable");
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(OLD_LOG_SECONDS);
    fs::File::options().write(true).open(&latest).and_then(|file| file.set_modified(old)).expect("the old log's time can be set");
}

#[test]
fn restart_without_world_gen_settings() {
    restart("restart-unsettled", false);
}

#[test]
fn restart_without_world_gen_settings_on_a_pack_overworld() {
    restart_prepared("restart-pack-overworld", false, true, with_pack_overworld);
}

fn without_eula(dir: &Path) {
    fs::write(dir.join("eula.txt"), "eula=false\n").expect("the scratch dir is writable");
}

fn without_files(dir: &Path) {
    fs::remove_file(dir.join("eula.txt")).expect("the scratch dir is writable");
    fs::remove_file(dir.join("server.properties")).expect("the scratch dir is writable");
}

fn with_latin1_settings(dir: &Path) {
    without_eula(dir);
    fs::write(dir.join("server.properties"), b"motd=caf\xe9\n").expect("the scratch dir is writable");
}

fn with_malformed_escape(dir: &Path) {
    fs::write(dir.join("server.properties"), "motd=\\u12\n").expect("the scratch dir is writable");
}

fn masked_secret(line: &str) -> String {
    match line.strip_prefix(SECRET_KEY) {
        Some(secret) => format!("{SECRET_KEY}<{} characters>", secret.len()),
        None => line.to_owned(),
    }
}

fn compare_settings(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_files(vanilla, ours, "the settings files", |root| {
        let without_date = |name: &str| {
            let text = fs::read_to_string(root.join(name)).unwrap_or_else(|error| format!("unreadable: {}", error.kind()));
            text.lines().enumerate().filter(|(index, _)| *index != DATE_LINE).map(|(_, line)| masked_secret(line)).collect::<Vec<_>>().join("\n")
        };
        format!("{}\n{}", without_date("server.properties"), without_date("eula.txt"))
    })
}

fn compare_files(vanilla: &Path, ours: &Path, what: &str, read: impl Fn(&Path) -> String) -> Vec<String> {
    let (theirs, mine) = (read(vanilla), read(ours));
    if theirs == mine {
        return Vec::new();
    }
    let only = |from: &str, other: &str| from.lines().filter(|line| !other.lines().any(|known| known == *line)).collect::<Vec<_>>().join("\n    ");
    vec![format!("{what} differs\n  only vanilla:\n    {}\n  only ours:\n    {}", only(&theirs, &mine), only(&mine, &theirs))]
}

fn compare_help(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_files(vanilla, ours, "the help text", |root| fs::read_to_string(root.join(launch::STDERR_LOG)).unwrap_or_default())
}

fn compare_pid_files(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_files(vanilla, ours, "the pid file", |root| match fs::read_to_string(root.join(PID_FILE)) {
        Ok(text) if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) => "a process id".to_owned(),
        Ok(text) => format!("not a process id: {text:?}"),
        Err(error) => format!("unreadable: {}", error.kind()),
    })
}

fn compare_universes(vanilla: &Path, ours: &Path) -> Vec<String> {
    compare_files(vanilla, ours, "the files outside the world", |root| {
        let names = |folder: PathBuf| {
            let mut names: Vec<String> = fs::read_dir(folder)
                .map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            names.retain(|name| name != launch::STDOUT_LOG && name != launch::STDERR_LOG && name != "libraries" && name != "versions");
            names.sort();
            names.join(" ")
        };
        format!("    .: {}\n    {UNIVERSE}: {}\n    {UNIVERSE}/{UNIVERSE_WORLD}: {}", names(root.to_owned()), names(root.join(UNIVERSE)), names(root.join(UNIVERSE).join(UNIVERSE_WORLD)))
    })
}

#[test]
fn command_line() {
    let flat = "level-type=flat\nlevel-seed=3\n";
    let stopped = |name, args| Case { name, properties: flat, args, chunks: false, starts: false };
    run(&stopped("unknown-option", &["--nope"]));
    run(&stopped("missing-argument", &["--port"]));
    run(&stopped("ambiguous-option", &["--s"]));
    run(&stopped("pid-file-missing-folder", &["--pidFile", "nowhere/pid.txt"]));
    run(&stopped("pid-file-folder", &["--pidFile", "."]));
    run_prepared(&stopped("no-eula", &[]), without_eula);
    run_checked(&stopped("first-run", &[]), without_files, &startup::MAIN_THREAD, compare_settings);
    run_checked(&stopped("latin1-settings", &[]), with_latin1_settings, &startup::MAIN_THREAD, compare_settings);
    run_prepared(&stopped("malformed-escape", &[]), with_malformed_escape);
    run_checked(&stopped("help", &["--help"]), |_| {}, &startup::MAIN_THREAD, compare_help);
    run_checked(
        &Case { name: "pid-file", properties: flat, args: &["--pidFile", PID_FILE], chunks: false, starts: true },
        |_| {},
        &startup::ALL_THREADS,
        compare_pid_files,
    );
    run_checked(
        &Case { name: "universe", properties: flat, args: &["--univ", UNIVERSE, "--world=other"], chunks: false, starts: true },
        |_| {},
        &startup::ALL_THREADS,
        compare_universes,
    );
}

#[test]
fn unreadable_port() {
    run(&Case { name: "port-word", properties: "level-type=flat
level-seed=3
", args: &["--port", "soon"], chunks: false, starts: false });
}

#[test]
fn broken_startup_settings() {
    run(&Case { name: "generator-broken", properties: "level-type=flat\ngenerator-settings={\"layers\":[\n", args: &[], chunks: false, starts: false });
    run(&Case { name: "generator-null", properties: "level-type=flat\ngenerator-settings=null\n", args: &[], chunks: false, starts: false });
    run(&Case { name: "broadcast-range", properties: "entity-broadcast-range-percentage=lots\n", args: &[], chunks: false, starts: false });
}

#[test]
fn text_filter_configs() {
    let cases = [
        ("filter-version", "text-filtering-config={}\ntext-filtering-version=7\n"),
        ("filter-broken", "text-filtering-config={\"apiServer\":\n"),
        ("filter-no-key", "text-filtering-config={\"apiServer\":\"https://filter.example\",\"apiKey\":\"\"}\n"),
        ("filter-bad-rule", "text-filtering-config={\"apiServer\":\"https://filter.example\",\"apiKey\":\"k\",\"ruleId\":\"one\"}\n"),
        ("filter-safety", "text-filtering-config={\"apiServer\":\"https://filter.example\",\"apiPath\":\"p\",\"scope\":\"s\",\"applicationId\":\"a\",\"tenantId\":\"t\",\"certificatePath\":\"missing.pfx\",\"fullyFilteredEvents\":[]}\ntext-filtering-version=1\n"),
    ];
    for (name, extra) in cases {
        let properties: &'static str = Box::leak(format!("level-type=flat\nlevel-seed=3\n{extra}").into_boxed_str());
        run(&Case { name, properties, args: &[], chunks: false, starts: true });
    }
    let crashing = [
        ("filter-safety-broken", "text-filtering-config={\"apiServer\":\n"),
        ("filter-safety-missing", "text-filtering-config={\"apiServer\":\"https://filter.example\",\"apiPath\":\"p\"}\n"),
        ("filter-safety-events", "text-filtering-config={\"apiServer\":\"https://filter.example\",\"apiPath\":\"p\",\"scope\":\"s\",\"applicationId\":\"a\",\"tenantId\":\"t\",\"certificatePath\":\"c\",\"fullyFilteredEvents\":[{}]}\n"),
    ];
    for (name, extra) in crashing {
        let properties: &'static str = Box::leak(format!("level-type=flat\nlevel-seed=3\n{extra}text-filtering-version=1\n").into_boxed_str());
        run(&Case { name, properties, args: &[], chunks: false, starts: false });
    }
}

fn with_undated_user_cache(dir: &Path) {
    fs::write(dir.join("usercache.json"), r#"[{"name":"Alice","uuid":"11111111-2222-4333-8444-555555555555","expiresOn":"soon"}]"#).expect("the scratch dir is writable");
}

fn with_broken_user_cache(dir: &Path) {
    fs::write(dir.join("usercache.json"), r#"[{"name":"Alice","uuid":"#).expect("the scratch dir is writable");
}

fn with_broken_ban_list(dir: &Path) {
    fs::write(dir.join("banned-players.json"), r#"[{"uuid":"11111111-2222-4333-8444-555555555555","name":"X","created":"#).expect("the scratch dir is writable");
}

fn with_broken_ip_bans(dir: &Path) {
    fs::write(dir.join("banned-ips.json"), r#"[{"ip":"1.2.3.4"} "x"]"#).expect("the scratch dir is writable");
}

fn with_object_whitelist(dir: &Path) {
    fs::write(dir.join("whitelist.json"), r#"{"not":"an array"}"#).expect("the scratch dir is writable");
}

fn with_lenient_ops(dir: &Path) {
    fs::write(dir.join("ops.json"), "# operators\n[{'uuid':'11111111-2222-4333-8444-555555555555', name: Op; level=4,},] trailing").expect("the scratch dir is writable");
}

fn run_list_case(name: &'static str, extra: fn(&Path), starts: bool) {
    run_compared(&Case { name, properties: "level-type=flat
level-seed=3
", args: &[], chunks: false, starts }, extra, &startup::ALL_THREADS);
}

#[test]
fn old_user_lists() {
    let case = Case { name: "old-lists", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: true };
    run_against(&case, old_lists::with_old_lists, &startup::ALL_THREADS, old_lists::compare, Vanilla::Live);
}

#[test]
fn online_old_user_lists() {
    let case = Case { name: "old-lists-online", properties: "level-type=flat\nlevel-seed=3\nonline-mode=true\n", args: &[], chunks: false, starts: true };
    run_against(&case, old_lists::with_online_lists, &startup::ALL_THREADS, old_lists::compare, Vanilla::Served);
}

#[test]
fn unreachable_old_user_lists() {
    let case = Case { name: "old-lists-outage", properties: "level-type=flat\nlevel-seed=3\nonline-mode=true\n", args: &[], chunks: false, starts: false };
    run_against(&case, old_lists::with_outage_list, &startup::ALL_THREADS, old_lists::compare, Vanilla::Served);
}

#[test]
fn broken_old_user_lists() {
    run_list_case("old-lists-pipes", old_lists::with_only_pipes, false);
    run_list_case("old-lists-stuck", old_lists::with_stuck_old_list, false);
    run_list_case("old-lists-broken", old_lists::with_broken_new_list, false);
}

#[test]
fn broken_ban_list() {
    run_list_case("broken-bans", with_broken_ban_list, false);
}

#[test]
fn broken_ip_ban_list() {
    run_list_case("broken-ip-bans", with_broken_ip_bans, false);
}

#[test]
fn object_whitelist() {
    run_list_case("object-whitelist", with_object_whitelist, true);
}

#[test]
fn lenient_ops() {
    run_list_case("lenient-ops", with_lenient_ops, true);
}

#[test]
fn broken_user_caches() {
    run_against(&Case { name: "user-cache-date", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: true }, with_undated_user_cache, &startup::ALL_THREADS, |_, _| Vec::new(), Vanilla::Live);
    run_against(&Case { name: "user-cache-broken", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: true }, with_broken_user_cache, &startup::ALL_THREADS, |_, _| Vec::new(), Vanilla::Live);
}

fn write_saved_data(path: &Path, data: Compound) {
    let mut root_tag = Compound::new();
    root_tag.insert("data".to_owned(), Tag::Compound(data));
    root_tag.insert("DataVersion".to_owned(), Tag::Int(calcite_world::DATA_VERSION));
    let mut written = Vec::new();
    write_named(&root_tag, &mut written);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&written).expect("gzip writes to memory");
    fs::create_dir_all(path.parent().expect("saved data lives in a folder")).expect("the scratch dir is writable");
    fs::write(path, encoder.finish().expect("gzip finishes")).expect("saved data is writable");
}

fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    let mut compound = Compound::new();
    for (key, tag) in entries {
        compound.insert(key.to_owned(), tag);
    }
    compound
}

fn with_broken_saved_data(dir: &Path) {
    let data = dir.join("world/data/minecraft");
    write_saved_data(&data.join("game_rules.dat"), compound(vec![
        ("minecraft:max_entity_cramming", Tag::Int(30)),
        ("minecraft:no_such_rule", Tag::Byte(1)),
        ("minecraft:random_tick_speed", Tag::Int(-5)),
        ("Bad Key", Tag::Byte(1)),
        ("minecraft:fall_damage", Tag::String("yes".to_owned())),
        ("minecraft:block_drops", Tag::Float(0.5)),
        ("minecraft:spawn_monsters", Tag::Long(1 << 32)),
    ]));
    write_saved_data(&data.join("weather.dat"), compound(vec![
        ("clear_weather_time", Tag::Int(100)),
        ("rain_time", Tag::Int(50)),
        ("raining", Tag::Byte(1)),
        ("thundering", Tag::String("no".to_owned())),
    ]));
    write_saved_data(&data.join("world_clocks.dat"), compound(vec![
        ("minecraft:overworld", Tag::Compound(compound(vec![("total_ticks", Tag::Long(5000)), ("rate", Tag::Float(-1.0))]))),
        ("minecraft:the_end", Tag::Compound(compound(vec![("total_ticks", Tag::Long(77)), ("paused", Tag::Byte(1))]))),
        ("minecraft:moon", Tag::Compound(compound(vec![("total_ticks", Tag::Long(1))]))),
        ("Bad", Tag::String("x".to_owned())),
    ]));
}

#[test]
fn broken_saved_data() {
    run_prepared(&Case { name: "broken-saved-data", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: true }, with_broken_saved_data);
}
