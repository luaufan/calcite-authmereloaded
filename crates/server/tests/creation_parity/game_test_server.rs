use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use calcite_parity::{scratch_dir, vanilla_main};

use super::launch::{self, STDERR_LOG, STDOUT_LOG};
use super::{MANIFEST_DIR, Slot, startup};

const VANILLA_MAIN: &str = "net.minecraft.gametest.Main";
const OUR_MAIN: &str = "gametest";
const RUNS_PACK: &str = "tests/network_parity/datapacks/game-test-runs/start/runs";
const PACKS: &str = "packs";
const REPORT: &str = "report.xml";
const OTHER_ENVIRONMENTS: [&str; 2] = ["data/sharp/test_instance/inline.json", "data/sharp/test_instance/weathered.json"];
const BROKEN_TEST: &str = "data/sharp/test_instance/typo.json";
const BROKEN_JSON: &str = r#"{"type":"minecraft:function","environment":"minecraft:default","function":"minecraft:always_pass","max_ticks":"many","structure":"minecraft:empty"}"#;
const EVERY_THREAD: [&[&str]; 1] = [&["["]];
const POSITION: &str = " tests are now running at position ";
const COMPLETE_IN: &str = " GAME TESTS COMPLETE IN ";
const OVERLOADED: &str = "Can't keep up! Is the server overloaded?";
const MASKED_ATTRIBUTES: [&str; 2] = ["time=\"", "timestamp=\""];
const MESSAGE_START: &str = "]: ";
const PROGRESS_MARKS: &str = " +xX_";
const RUN_LIMIT: Duration = Duration::from_secs(240);
const POLL: Duration = Duration::from_millis(50);

struct Run {
    name: &'static str,
    args: &'static [&'static str],
    prepare: fn(&Path),
}

#[test]
fn game_test_server_runs_a_pack() {
    run(&Run { name: "runs-a-pack", args: &["--packs", PACKS, "--tests", "sharp:*", "--report", REPORT], prepare: with_default_tests });
}

fn with_default_tests(dir: &Path) {
    with_runs_pack(dir);
    for test in OTHER_ENVIRONMENTS {
        fs::remove_file(dir.join(PACKS).join("runs").join(test)).expect("the copied pack has the test");
    }
}

#[test]
fn game_test_server_without_matching_tests() {
    run(&Run { name: "no-match", args: &["--packs", PACKS, "--tests", "nothing:*"], prepare: with_runs_pack });
}

#[test]
fn game_test_server_verifies_without_tests() {
    run(&Run { name: "verify-alone", args: &["--verify", "true"], prepare: with_runs_pack });
}

#[test]
fn game_test_server_repeats_tests() {
    run(&Run { name: "repeats", args: &["--packs", PACKS, "--tests", "sharp:b*", "--repeatCount", "3", "--report", REPORT], prepare: with_default_tests });
}

#[test]
fn game_test_server_runs_an_inline_environment() {
    run(&Run { name: "inline", args: &["--packs", PACKS, "--tests", "sharp:inline", "--report", REPORT], prepare: with_runs_pack });
}

#[test]
fn game_test_server_runs_a_weather_environment() {
    run(&Run { name: "weathered", args: &["--packs", PACKS, "--tests", "sharp:weathered", "--report", REPORT], prepare: with_runs_pack });
}

#[test]
fn game_test_server_verifies_a_test() {
    run(&Run { name: "verify-inline", args: &["--packs", PACKS, "--tests", "sharp:inline", "--verify", "true", "--report", REPORT], prepare: with_runs_pack });
}

#[test]
fn game_test_server_with_a_broken_test() {
    run(&Run { name: "broken-test", args: &["--packs", PACKS], prepare: with_broken_test });
}

fn with_runs_pack(dir: &Path) {
    copy_dir(&Path::new(MANIFEST_DIR).join(RUNS_PACK), &dir.join(PACKS).join("runs"));
}

fn with_broken_test(dir: &Path) {
    with_runs_pack(dir);
    fs::write(dir.join(PACKS).join("runs").join(BROKEN_TEST), BROKEN_JSON).expect("the scratch dir is writable");
}

fn copy_dir(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("the scratch dir is writable");
    for entry in fs::read_dir(source).expect("the pack is readable").flatten() {
        let target = destination.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("the scratch dir is writable");
        }
    }
}

fn run(case: &Run) {
    let _slot = Slot::take();
    let vanilla_dir = scratch_dir(&format!("gametest-{}-vanilla", case.name));
    let our_dir = scratch_dir(&format!("gametest-{}-ours", case.name));
    let mut args = vec!["--universe", "universe"];
    args.extend(case.args);
    (case.prepare)(&vanilla_dir);
    (case.prepare)(&our_dir);
    let vanilla = vanilla_main(MANIFEST_DIR, &vanilla_dir, &[], VANILLA_MAIN, &args);
    let mut our_args = vec![OUR_MAIN];
    our_args.extend(&args);
    let ours = launch::ours(&our_dir, &our_args);
    let (vanilla_code, our_code) = thread::scope(|scope| {
        let vanilla = scope.spawn(|| run_to_exit(vanilla, &vanilla_dir, "vanilla"));
        let ours = scope.spawn(|| run_to_exit(ours, &our_dir, "our server"));
        (vanilla.join().expect("vanilla's runner didn't panic"), ours.join().expect("our runner didn't panic"))
    });
    let mut failures = Vec::new();
    if vanilla_code != our_code {
        failures.push(format!("the exit code differs: vanilla {vanilla_code:?}, ours {our_code:?}"));
    }
    let corners = [mask_console(&vanilla_dir), mask_console(&our_dir)];
    failures.extend(startup::compare(&vanilla_dir, &our_dir, &EVERY_THREAD));
    let reports = [(&vanilla_dir, corners[0]), (&our_dir, corners[1])].map(|(dir, corner)| fs::read_to_string(dir.join(REPORT)).map(|report| masked_report(&report, corner)).ok());
    if reports[0] != reports[1] {
        failures.push(format!("the report differs\n  vanilla:\n{:?}\n  ours:\n{:?}", reports[0], reports[1]));
    }
    assert!(failures.is_empty(), "{}: {} differences\n{}", case.name, failures.len(), failures.join("\n"));
}

fn run_to_exit(mut command: Command, dir: &Path, what: &str) -> Option<i32> {
    let log = File::create(dir.join(STDOUT_LOG)).expect("the log is writable");
    let errors = File::create(dir.join(STDERR_LOG)).expect("the log is writable");
    let mut child = command.stdin(Stdio::null()).stdout(log).stderr(errors).spawn().unwrap_or_else(|error| panic!("{what} can't start: {error}"));
    let deadline = Instant::now() + RUN_LIMIT;
    loop {
        if let Some(status) = child.try_wait().expect("the server's state can be read") {
            return status.code();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{what} didn't exit in time");
        }
        thread::sleep(POLL);
    }
}

fn mask_console(dir: &Path) -> Option<[i64; 2]> {
    let path = dir.join(STDOUT_LOG);
    let text = fs::read_to_string(&path).unwrap_or_default();
    let last_bar = text.lines().enumerate().filter(|(_, line)| is_progress_bar(line)).map(|(index, _)| index).last();
    let mut corner = None;
    let mut masked = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if is_progress_bar(line) && Some(index) != last_bar || line.contains(OVERLOADED) {
            continue;
        }
        if let Some(start) = line.find(POSITION) {
            let numbers: Vec<i64> = line[start + POSITION.len()..].trim_end_matches('!').split(", ").filter_map(|number| number.parse().ok()).collect();
            if let [x, _, z] = numbers[..] {
                corner = Some([x, z]);
            }
            masked.push(format!("{}<position>", &line[..start + POSITION.len()]));
        } else if let Some(start) = line.find(COMPLETE_IN) {
            masked.push(format!("{}<time>", &line[..start + COMPLETE_IN.len()]));
        } else {
            masked.push(line.to_owned());
        }
    }
    fs::write(&path, masked.join("
") + "
").expect("the log is writable");
    corner
}

fn is_progress_bar(line: &str) -> bool {
    let message = line.split_once(MESSAGE_START).map_or("", |(_, message)| message);
    message.len() >= 2 && message.starts_with('[') && message.ends_with(']') && message[1..message.len() - 1].chars().all(|mark| PROGRESS_MARKS.contains(mark))
}

fn masked_report(report: &str, corner: Option<[i64; 2]>) -> String {
    let mut masked = relative_positions(report, corner);
    for attribute in MASKED_ATTRIBUTES {
        let mut from = 0;
        while let Some(found) = masked[from..].find(attribute) {
            let start = from + found + attribute.len();
            let Some(end) = masked[start..].find('"') else {
                break;
            };
            masked.replace_range(start..start + end, "<masked>");
            from = start;
        }
    }
    masked
}

fn relative_positions(text: &str, corner: Option<[i64; 2]>) -> String {
    let Some([corner_x, corner_z]) = corner else {
        return text.to_owned();
    };
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..=open]);
        rest = &rest[open + 1..];
        let Some(close) = rest.find(')') else {
            continue;
        };
        let numbers: Vec<i64> = rest[..close].split(", ").filter_map(|number| number.parse().ok()).collect();
        if let [x, y, z] = numbers[..] {
            out.push_str(&format!("{}, {y}, {}", x - corner_x, z - corner_z));
            rest = &rest[close..];
        }
    }
    out.push_str(rest);
    out
}
