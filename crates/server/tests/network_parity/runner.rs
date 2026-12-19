use std::any::Any;
use std::collections::VecDeque;
use std::env;
use std::fs::{self, File};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::headroom::{AVAILABLE_MEMORY, Headroom, MOST_LOAD, TOTAL_MEMORY, memory_kib};
use super::overrun::Overruns;
use super::pair::{self, Mode, Pair, Reference, Setup};
use super::schedule::{Kind, Remembered, Timed};
use super::services::MojangKey;
use super::tape::Tape;
use super::{Group, clock, crossing, dragons, ender_eyes, explorer_maps, far_structures, locate, maps, nether_anchor, noise, portal_rules, players, portal_entities, portals, reloading, returning, schedule, tape_key, upgraded_world, wild_mobs};
use super::world::World;

const JOBS_VARIABLE: &str = "PARITY_JOBS";
const PAIRS_VARIABLE: &str = "PARITY_PAIRS";
const TIMING_VARIABLE: &str = "PARITY_TIMING";
const HOST_LOCKS: &str = "calcite-vanilla-pairs";
const WAITING_PREFIX: &str = "waiting-";
const HOST_RETRY: Duration = Duration::from_millis(250);
const PAIR_MEMORY_KIB: u64 = 1536 * 1024;
const CORES_PER_PAIR: usize = 2;
const GROUPS_PER_CORE: usize = 2;
const HEAVY_LOAD: usize = 3;
const ADMISSION_RETRY: Duration = Duration::from_millis(100);
const WATCH_INTERVAL: Duration = Duration::from_millis(250);
const SOLO: &str = include_str!("solo.txt");

struct Permits {
    free: Mutex<usize>,
    freed: Condvar,
    host: Mutex<Vec<File>>,
}

impl Permits {
    fn take(&self) -> Permit<'_> {
        let mut free = self.free.lock().expect("no permit holder panicked");
        while *free == 0 {
            free = self.freed.wait(free).expect("no permit holder panicked");
        }
        *free -= 1;
        drop(free);
        let held = self.host.lock().expect("no permit holder panicked").len();
        let lock = host_permit(held);
        self.host.lock().expect("no permit holder panicked").push(lock);
        Permit(self)
    }

    fn any_free(&self) -> bool {
        *self.free.lock().expect("no permit holder panicked") > 0
    }

}

struct Permit<'a>(&'a Permits);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let permits = self.0;
        permits.host.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop();
        *permits.free.lock().unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        permits.freed.notify_one();
    }
}

struct Inputs<'a> {
    saved_players: &'a [returning::SavedPlayer],
    key: &'a MojangKey,
    vanilla_pairs: &'a Permits,
    remembered: &'a Remembered,
    overruns: &'a Overruns,
    timed: &'a Mutex<Vec<Timed<'static>>>,
    clock_sensitive: &'a Mutex<Vec<&'static str>>,
}

struct Outcome {
    failures: Vec<String>,
    replayed: bool,
    overran: bool,
}

pub fn group_world(group: &str) -> World {
    if [noise::GROUP, explorer_maps::GROUP, ender_eyes::GROUP, locate::GROUP, far_structures::GROUP, wild_mobs::NOISE_SPAWNING_GROUP, wild_mobs::NOISE_TICKS_GROUP].contains(&group) {
        World::Noise
    } else if group == upgraded_world::GROUP {
        World::PreviousNoise
    } else if [portals::GROUP, crossing::GROUP, portal_entities::GROUP, maps::NETHER_GROUP, reloading::GROUP, dragons::GROUP, wild_mobs::NETHER_SPAWNING_GROUP, wild_mobs::END_SPAWNING_GROUP, nether_anchor::GROUP, portal_rules::GROUP].contains(&group) {
        World::Portal
    } else {
        World::Flat
    }
}

fn solo_groups(known: &[&str]) -> Vec<&'static str> {
    SOLO.lines()
        .filter(|line| !line.is_empty())
        .inspect(|name| assert!(known.contains(name), "solo.txt names unknown group {name:?}"))
        .collect()
}

fn load(group: &str) -> usize {
    if pair::wide_view(group) || group_world(group) != World::Flat { HEAVY_LOAD } else { 1 }
}

fn panic_text(panic: &(dyn Any + Send)) -> String {
    panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned())).unwrap_or_else(|| "a panic without a message".to_owned())
}

fn count(variable: &str, default: usize) -> usize {
    env::var(variable).map_or(default, |jobs| jobs.parse().unwrap_or_else(|_| panic!("{variable} is a number, not {jobs:?}")))
}

fn cores() -> usize {
    thread::available_parallelism().map_or(1, |cores| cores.get())
}

fn host_pairs() -> usize {
    let by_memory = memory_kib(TOTAL_MEMORY).map_or(1, |kib| (kib / PAIR_MEMORY_KIB) as usize);
    by_memory.min(cores() / CORES_PER_PAIR).max(1)
}

fn host_permit(held: usize) -> File {
    let dir: PathBuf = env::temp_dir().join(HOST_LOCKS);
    fs::create_dir_all(&dir).expect("the host lock folder can be created");
    let marker = dir.join(format!("{WAITING_PREFIX}{}", std::process::id()));
    loop {
        if held == 0 || !others_waiting(&dir) {
            for index in 0..host_pairs() {
                let file = File::create(dir.join(format!("{index}.lock"))).expect("a host lock file can be opened");
                if file.try_lock().is_ok() {
                    let _ = fs::remove_file(&marker);
                    return file;
                }
            }
        }
        if held == 0 {
            File::create(&marker).expect("a host waiting marker can be created");
        }
        thread::sleep(HOST_RETRY);
    }
}

fn others_waiting(dir: &Path) -> bool {
    let own = std::process::id().to_string();
    fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|name| name.strip_prefix(WAITING_PREFIX)) else {
            return false;
        };
        let alive = Path::new("/proc").join(pid).exists();
        if !alive {
            let _ = fs::remove_file(entry.path());
        }
        alive && pid != own
    })
}

fn vanilla_pairs() -> usize {
    let available = memory_kib(AVAILABLE_MEMORY);
    let by_memory = available.map_or(1, |kib| (kib / PAIR_MEMORY_KIB) as usize);
    count(PAIRS_VARIABLE, by_memory.min(cores() / CORES_PER_PAIR).max(1))
}

pub fn report_time(group: &str, started: Instant) {
    if env::var_os(TIMING_VARIABLE).is_some() {
        eprintln!("group\t{group}\t{}", started.elapsed().as_millis());
    }
}

fn whitelisted(group: &Group) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Vec::new();
    for name in group.whitelisted {
        if !names.contains(name) {
            names.push(name);
        }
    }
    names
}

fn run_once(group: &Group, inputs: &Inputs, reference: Reference) -> Outcome {
    let whitelisted = whitelisted(group);
    let world = group_world(group.name).generated();
    let named = if group.mode != Mode::Online { tape_key::saved_players(group.name) } else { Vec::new() };
    let saved_players: Vec<&returning::SavedPlayer> = inputs.saved_players.iter().filter(|player| named.contains(&player.name)).collect();
    let setup = Setup {
        mode: group.mode,
        world: &world,
        saved_players: &saved_players,
        whitelisted: &whitelisted,
        key: inputs.key,
    };
    let live = reference == Reference::Live || !Tape::ready(group.name) || reference == Reference::Retaped;
    let _permit = live.then(|| inputs.vanilla_pairs.take());
    let started = Instant::now();
    let mut pair = Pair::start(group.name, &setup, reference);
    let replayed = pair.replaying();
    let kind = if replayed && reference == Reference::TapedSlowly { Kind::Slowed } else { Kind::of(replayed) };
    let limit = inputs.remembered.limit(group.name, kind).or_else(|| inputs.remembered.limit(group.name, Kind::of(replayed)));
    inputs.overruns.watch(group.name, started, limit, &pair);
    report_time(&format!("{} startup", group.name), started);
    let compared = panic::catch_unwind(AssertUnwindSafe(|| {
        let mut failures = players::compare_files(&pair.vanilla_startup(), &pair.ours.dir);
        failures.extend((group.run)(&mut pair));
        failures.extend(pair.finish());
        if group.mode != Mode::Online {
            failures.extend(returning::unplaced(&pair.ours.dir.join("world"), &named));
        }
        failures
    }));
    let duration = started.elapsed();
    let overran = inputs.overruns.finish(group.name);
    let failures = match (compared, &overran) {
        (Ok(failures), None) => failures,
        (Ok(mut failures), Some(overran)) => {
            failures.insert(0, overran.clone());
            failures
        }
        (Err(panic), Some(overran)) => vec![overran.clone(), format!("panicked after that: {}", panic_text(panic.as_ref()))],
        (Err(panic), None) => panic::resume_unwind(panic),
    };
    let dirs = [pair.vanilla.dir.clone(), pair.ours.dir.clone()];
    drop(pair);
    if failures.is_empty() {
        for dir in dirs {
            fs::remove_dir_all(&dir).unwrap_or_else(|error| panic!("cannot remove {}: {error}", dir.display()));
        }
    }
    report_time(group.name, started);
    inputs.timed.lock().expect("no group panicked while timing").push(Timed { group: group.name, kind, duration, passed: failures.is_empty() });
    Outcome {
        failures: failures.into_iter().map(|failure| format!("{}: {failure}", group.name)).collect(),
        replayed,
        overran: overran.is_some(),
    }
}

fn run_group(group: &Group, inputs: &Inputs) -> Vec<String> {
    let reference = if Tape::wanted() { Reference::Taped } else { Reference::Live };
    let outcome = run_once(group, inputs, reference);
    if outcome.failures.is_empty() || !outcome.replayed || outcome.overran {
        return outcome.failures;
    }
    let speed = clock::replay_speed();
    let mut failures = outcome.failures;
    if speed > 1 {
        eprintln!("{} failed against its tape at clock speed {speed}, so it replays once at speed 1:
{}", group.name, failures.join("
"));
        let slowed = run_once(group, inputs, Reference::TapedSlowly);
        if slowed.failures.is_empty() {
            eprintln!("{} passed against its tape at clock speed 1", group.name);
            inputs.clock_sensitive.lock().expect("no group panicked while reporting").push(group.name);
            return slowed.failures;
        }
        if !slowed.replayed || slowed.overran {
            return slowed.failures;
        }
        failures = slowed.failures;
    }
    eprintln!("{} failed against its tape, so it runs against vanilla again:
{}", group.name, failures.join("
"));
    run_once(group, inputs, Reference::Retaped).failures
}

struct Queues {
    taped: VecDeque<usize>,
    live: VecDeque<usize>,
}

struct Floor<'a> {
    groups: &'a [&'a Group],
    queues: Mutex<Queues>,
    headroom: Option<Headroom>,
}

impl Floor<'_> {
    fn pick(&self, vanilla_pairs: &Permits) -> Option<Option<(usize, usize)>> {
        let mut queues = self.queues.lock().expect("no worker panicked while picking");
        if !queues.live.is_empty() && vanilla_pairs.any_free() {
            return Some(queues.live.pop_front().map(|index| (index, 0)));
        }
        let Some(&index) = queues.taped.front() else {
            return Some(queues.live.pop_front().map(|index| (index, 0)));
        };
        let load = load(self.groups[index].name);
        if self.headroom.as_ref().is_some_and(|headroom| !headroom.admit(load)) {
            return None;
        }
        queues.taped.pop_front();
        Some(Some((index, load)))
    }

    fn next_group(&self, vanilla_pairs: &Permits) -> Option<(usize, usize)> {
        loop {
            if let Some(picked) = self.pick(vanilla_pairs) {
                return picked;
            }
            thread::sleep(ADMISSION_RETRY);
        }
    }

    fn work(&self, inputs: &Inputs, results: &Mutex<Vec<Option<Vec<String>>>>) {
        while let Some((index, load)) = self.next_group(inputs.vanilla_pairs) {
            let failures = run_group(self.groups[index], inputs);
            if let Some(headroom) = &self.headroom {
                headroom.release(load);
            }
            results.lock().expect("no group panicked while reporting")[index] = Some(failures);
        }
    }
}

struct Finished<'a>(&'a AtomicBool);

impl Drop for Finished<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn run_all(groups: &[&Group], known: &[&str], saved_players: &[returning::SavedPlayer], key: &MojangKey) -> Vec<String> {
    let started = Instant::now();
    let vanilla_pairs = Permits {
        free: Mutex::new(vanilla_pairs()),
        freed: Condvar::new(),
        host: Mutex::new(Vec::new()),
    };
    let remembered = Remembered::load();
    let overruns = Overruns::default();
    let timed = Mutex::new(Vec::new());
    let clock_sensitive = Mutex::new(Vec::new());
    let inputs = Inputs { saved_players, key, vanilla_pairs: &vanilla_pairs, remembered: &remembered, overruns: &overruns, timed: &timed, clock_sensitive: &clock_sensitive };
    let fixed = cores() * GROUPS_PER_CORE;
    let headroom = if env::var_os(JOBS_VARIABLE).is_some() { None } else { Headroom::measured(fixed) };
    let most = if headroom.is_some() { MOST_LOAD } else { count(JOBS_VARIABLE, fixed) };
    let jobs = most.min(groups.len()).max(1);
    let kinds: Vec<(&str, Kind)> = groups.iter().map(|group| (group.name, Kind::of(Tape::ready(group.name)))).collect();
    let solo = solo_groups(known);
    let alone: Vec<usize> = (0..groups.len()).filter(|&index| solo.contains(&groups[index].name)).collect();
    let (taped, live): (VecDeque<usize>, VecDeque<usize>) =
        remembered.longest_first(&kinds).into_iter().filter(|index| !alone.contains(index)).partition(|&index| kinds[index].1 == Kind::Replayed);
    let floor = Floor { groups, queues: Mutex::new(Queues { taped, live }), headroom };
    let results: Mutex<Vec<Option<Vec<String>>>> = Mutex::new(vec![None; groups.len()]);
    let finished = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !finished.load(Ordering::Relaxed) {
                if let Some(headroom) = &floor.headroom {
                    headroom.sample();
                }
                overruns.check();
                thread::sleep(WATCH_INTERVAL);
            }
        });
        let _finished = Finished(&finished);
        thread::scope(|workers| {
            for _ in 0..jobs {
                workers.spawn(|| floor.work(&inputs, &results));
            }
        });
        for &index in &alone {
            eprintln!("{} runs alone, because it fails under load", groups[index].name);
            let failures = run_group(groups[index], &inputs);
            results.lock().expect("no group panicked while reporting")[index] = Some(failures);
        }
    });
    let timed = timed.into_inner().expect("no group panicked while timing");
    schedule::remember(&timed, known);
    schedule::report_slowest(&timed);
    if let Some(headroom) = &floor.headroom {
        eprintln!("most replayed load at once: {}", headroom.most());
    }
    let mut clock_sensitive = clock_sensitive.into_inner().expect("no group panicked while reporting");
    clock_sensitive.sort_unstable();
    if !clock_sensitive.is_empty() {
        eprintln!("clock-sensitive groups (failed at clock speed {}, passed at 1): {}", clock::replay_speed(), clock_sensitive.join(", "));
    }
    report_time("all", started);
    results
        .into_inner()
        .expect("no group panicked while reporting")
        .into_iter()
        .flatten()
        .flatten()
        .collect()
}
