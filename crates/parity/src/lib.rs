use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Once, OnceLock};

use calcite_vanilla::Vanilla;

mod folder;
mod java;
mod quick_start;
mod shelf;

pub use folder::{FOLDER_SHELF, FolderRun};
pub use java::{Helper, JAVA_SHELF, run_java};
use quick_start::Launch;

const SEEDED_ENTITIES: &str = "tests/network_parity/SeededEntities.java";
const SEEDED_MANIFEST: &str = "Premain-Class: SeededEntities
";

pub fn seeded_entities_agent(manifest_dir: &str) -> PathBuf {
    static AGENT: OnceLock<PathBuf> = OnceLock::new();
    AGENT.get_or_init(|| build_seeded_entities_agent(manifest_dir)).clone()
}

fn build_seeded_entities_agent(manifest_dir: &str) -> PathBuf {
    let vanilla = Vanilla::locate(Path::new(manifest_dir));
    let bin = vanilla.java().parent().expect("java sits in a bin folder").to_path_buf();
    let dir = scratch_dir("seeded-entities");
    let classes = dir.join("classes");
    let manifest = dir.join("manifest.txt");
    let agent = dir.join("seeded-entities.jar");
    fs::write(&manifest, SEEDED_MANIFEST).unwrap_or_else(|error| panic!("cannot write {}: {error}", manifest.display()));
    let compiled = Command::new(bin.join("javac"))
        .arg("-d")
        .arg(&classes)
        .arg(Path::new(manifest_dir).join(SEEDED_ENTITIES))
        .status()
        .unwrap_or_else(|error| panic!("cannot start javac: {error}"));
    assert!(compiled.success(), "javac failed on {SEEDED_ENTITIES}");
    let packed = Command::new(bin.join("jar"))
        .args(["--create", "--file"])
        .arg(&agent)
        .arg("--manifest")
        .arg(&manifest)
        .arg("-C")
        .arg(&classes)
        .arg(".")
        .status()
        .unwrap_or_else(|error| panic!("cannot start jar: {error}"));
    assert!(packed.success(), "jar failed on the seeded entities agent");
    agent
}

const SERVER_MAIN: &str = "net.minecraft.server.Main";

pub fn vanilla_server(manifest_dir: &str, dir: &Path, args: &[&str]) -> Command {
    vanilla_server_with(manifest_dir, dir, &[], args)
}

pub fn vanilla_server_with(
    manifest_dir: &str,
    dir: &Path,
    jvm_args: &[String],
    args: &[&str],
) -> Command {
    vanilla_main(manifest_dir, dir, jvm_args, SERVER_MAIN, args)
}

pub fn vanilla_main(
    manifest_dir: &str,
    dir: &Path,
    jvm_args: &[String],
    main_class: &str,
    args: &[&str],
) -> Command {
    launch(&Vanilla::locate(Path::new(manifest_dir)), dir, jvm_args, main_class, args)
}

pub fn previous_vanilla_server(manifest_dir: &str, dir: &Path, args: &[&str]) -> Command {
    launch(&Vanilla::locate_previous(Path::new(manifest_dir)), dir, &[], SERVER_MAIN, args)
}

fn launch(vanilla: &Vanilla, dir: &Path, jvm_args: &[String], main_class: &str, args: &[&str]) -> Command {
    let classpath =
        env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
    let mut command = Command::new(vanilla.java());
    command
        .arg(quick_start::flag(vanilla, Launch::of(jvm_args)))
        .args(jvm_args)
        .arg("-cp")
        .arg(classpath)
        .arg(main_class)
        .args(args)
        .current_dir(dir);
    command
}

pub fn provide_game_jar(manifest_dir: &str, dir: &Path) {
    let vanilla = Vanilla::locate(Path::new(manifest_dir));
    let target = calcite_gamefiles::game_jar(dir);
    if target.exists() {
        return;
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|error| panic!("cannot create {}: {error}", parent.display()));
    }
    fs::hard_link(vanilla.game_jar(), &target)
        .or_else(|_| fs::copy(vanilla.game_jar(), &target).map(|_| ()))
        .unwrap_or_else(|error| panic!("cannot place the game jar in {}: {error}", target.display()));
}

pub fn install_reference() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let jar = Vanilla::locate(Path::new(env!("CARGO_MANIFEST_DIR"))).game_jar();
        let bytes = fs::read(&jar).unwrap_or_else(|error| panic!("cannot read {}: {error}; run tools/vanilla.sh", jar.display()));
        let file = fs::File::open(&jar).unwrap_or_else(|error| panic!("cannot open {}: {error}", jar.display()));
        calcite_data::install_game_files(calcite_gamefiles::read(file, bytes).unwrap_or_else(|error| panic!("cannot read {}: {error}", jar.display())));
    });
}

const SCRATCH_PREFIX: &str = "calcite-parity-";
static SWEEP: Once = Once::new();

fn sweep_finished_runs() {
    let Ok(entries) = fs::read_dir(env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix(SCRATCH_PREFIX))
            .and_then(|rest| rest.rsplit('-').next())
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != std::process::id()
            && !Path::new("/proc").join(pid.to_string()).exists()
            && let Err(error) = fs::remove_dir_all(entry.path())
        {
            eprintln!("cannot remove {}: {error}", entry.path().display());
        }
    }
}

pub fn scratch_dir(name: &str) -> PathBuf {
    SWEEP.call_once(sweep_finished_runs);
    let dir = env::temp_dir().join(format!("{SCRATCH_PREFIX}{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir)
            .unwrap_or_else(|error| panic!("cannot clear {}: {error}", dir.display()));
    }
    fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("cannot create {}: {error}", dir.display()));
    dir
}

pub fn scratch_label(dir: &Path) -> String {
    let name = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.strip_prefix(SCRATCH_PREFIX).unwrap_or(&name);
    name.rsplit_once('-').map_or(name, |(label, _)| label).to_owned()
}

pub fn double_bits(value: f64) -> i64 {
    if value.is_nan() {
        0x7FF8_0000_0000_0000
    } else {
        value.to_bits() as i64
    }
}

pub fn float_bits(value: f32) -> i64 {
    if value.is_nan() {
        0x7FC0_0000
    } else {
        i64::from(value.to_bits() as i32)
    }
}

const MAX_ULPS: u64 = 4;

pub struct Comparison {
    pub approximate: usize,
    pub inexact: usize,
}

const FOLLOWING_LINES: usize = 3;

fn following(lines: &[String], index: usize) -> &[String] {
    let start = (index + 1).min(lines.len());
    &lines[start..(start + FOLLOWING_LINES).min(lines.len())]
}

pub fn compare_lines(vanilla: &[String], ours: &[String]) -> Comparison {
    let mut comparison = Comparison {
        approximate: 0,
        inexact: 0,
    };
    for (index, (expected, actual)) in vanilla.iter().zip(ours).enumerate() {
        let approximate = expected.starts_with('~');
        comparison.approximate += usize::from(approximate);
        if expected == actual {
            continue;
        }
        assert!(
            approximate && few_ulps_apart(expected, actual),
            "line {} differs from vanilla\nvanilla: {expected}\nours:    {actual}\nvanilla then: {:?}\nours then:    {:?}",
            index + 1,
            following(vanilla, index),
            following(ours, index)
        );
        comparison.inexact += 1;
    }
    assert_eq!(
        vanilla.len(),
        ours.len(),
        "vanilla printed {} lines, we printed {}",
        vanilla.len(),
        ours.len()
    );
    comparison
}

fn few_ulps_apart(expected: &str, actual: &str) -> bool {
    let (Some((expected_label, expected_bits)), Some((actual_label, actual_bits))) =
        (expected.rsplit_once('='), actual.rsplit_once('='))
    else {
        return false;
    };
    let (Ok(expected_bits), Ok(actual_bits)) =
        (expected_bits.parse::<i64>(), actual_bits.parse::<i64>())
    else {
        return false;
    };
    expected_label == actual_label && expected_bits.abs_diff(actual_bits) <= MAX_ULPS
}
