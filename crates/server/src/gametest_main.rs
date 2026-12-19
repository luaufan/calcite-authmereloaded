use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::game::{HeadlessRun, PACKS, Reporter};
use crate::log::{self, MAIN_THREAD};
use crate::options::{Options, Spec};
use crate::world::session_lock::SessionLock;

const FLAGS: [&str; 1] = ["help"];
const VALUED: [&str; 6] = ["universe", "report", "tests", "verify", "repeatCount", "packs"];
const SPEC: Spec = Spec::new(&FLAGS, &VALUED, true);
const HELP: &str = concat!(
    "Option                   Description                                       \n",
    "------                   -----------                                       \n",
    "--help                                                                     \n",
    "--packs <String>         A folder of datapacks to include in the world     \n",
    "--repeatCount <Integer>  Runs each of the specified tests this many times  \n",
    "                           (default: 1)                                    \n",
    "--report <File>          Exports results in a junit-like XML report at the \n",
    "                           given path.                                     \n",
    "--tests <String>         Which test(s) to run (namespaced ID selector using\n",
    "                           wildcards). Empty means run all.                \n",
    "--universe <String>      The path to where the test server world will be   \n",
    "                           created. Any existing folder will be replaced.  \n",
    "                           (default: gametestserver)                       \n",
    "--verify <Boolean>       Runs the tests specified with `test` or           \n",
    "                           `testNamespace` 100 times for each 90 degree    \n",
    "                           rotation step (default: false)                  \n",
);
const DEFAULT_UNIVERSE: &str = "gametestserver";
pub const LEVEL_NAME: &str = "gametestworld";
const DEFAULT_REPEAT_COUNT: i32 = 1;
const ZIP_SUFFIX: &str = ".zip";
const TRUE: &str = "true";
const SYSTEM_EXIT_FAILURE: u8 = 255;
const UNCAUGHT: u8 = 1;

fn uncaught(exception: &str) -> ExitCode {
    eprintln!("Exception in thread \"{MAIN_THREAD}\" {exception}");
    ExitCode::from(UNCAUGHT)
}

fn io_exception(path: &Path, error: &io::Error) -> String {
    calcite_java::file_exception(path, error)
}

fn repeat_count(options: &Options) -> Result<i32, String> {
    options.value("repeatCount").map_or(Ok(DEFAULT_REPEAT_COUNT), |text| {
        text.parse().map_err(|_| {
            let cause = format!("java.lang.NumberFormatException: For input string: \"{text}\"");
            format!("joptsimple.OptionArgumentConversionException: Cannot parse argument '{text}' of option repeatCount\nCaused by: joptsimple.internal.ReflectionException: {cause}\nCaused by: {cause}")
        })
    })
}

pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let options = match Options::parse(&SPEC, args) {
        Ok(options) => options,
        Err(exception) => return uncaught(&exception),
    };
    if options.has("help") {
        eprint!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let verify = options.value("verify").is_some_and(|text| text.eq_ignore_ascii_case(TRUE));
    let selection = options.value("tests").map(str::to_owned);
    if verify && selection.is_none() {
        log::error_from(MAIN_THREAD, "Please specify a test selection to run the verify option. For example: --verify --tests example:test_something_*");
        return ExitCode::from(SYSTEM_EXIT_FAILURE);
    }
    if verify && options.value("repeatCount").is_some() {
        log::info_from(MAIN_THREAD, "Flag --verify is true, the --repeatCount value will be ignored");
    }
    let universe = options.value("universe").unwrap_or(DEFAULT_UNIVERSE);
    let cwd = env::current_dir().map(|dir| dir.display().to_string()).unwrap_or_default();
    log::info_from(MAIN_THREAD, &format!("Running GameTestMain with cwd '{cwd}', universe path '{universe}'"));
    let reporter = options.value("report").map_or(Reporter::Log, |path| Reporter::junit(PathBuf::from(path)));
    let config = match crate::bootstrap(false) {
        Ok((config, _)) => config,
        Err(code) => return code,
    };
    let universe = Path::new(universe);
    if let Err(exception) = create_or_reset_dir(universe) {
        return uncaught(&exception);
    }
    if let Some(packs) = options.value("packs")
        && let Err(exception) = copy_packs(universe, Path::new(packs))
    {
        return uncaught(&exception);
    }
    let session = match SessionLock::create(&universe.join(LEVEL_NAME)) {
        Ok(session) => session,
        Err(exception) => return uncaught(&exception),
    };
    let repeat_count = match repeat_count(&options) {
        Ok(count) => count,
        Err(exception) => return uncaught(&exception),
    };
    let run = HeadlessRun { selection, verify, repeat_count, reporter };
    crate::gametest_server::run(&config, universe, session, run)
}

fn create_or_reset_dir(universe: &Path) -> Result<(), String> {
    if universe.exists() {
        fs::remove_dir_all(universe).map_err(|error| io_exception(universe, &error))?;
    }
    fs::create_dir_all(universe).map_err(|error| io_exception(universe, &error))
}

fn copy_packs(universe: &Path, source: &Path) -> Result<(), String> {
    let world_packs = universe.join(LEVEL_NAME).join(&PACKS.folder);
    fs::create_dir_all(&world_packs).map_err(|error| io_exception(&world_packs, &error))?;
    if !source.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(source).map_err(|error| io_exception(source, &error))? {
        let path = entry.map_err(|error| io_exception(source, &error))?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let destination = world_packs.join(&name);
        if path.is_dir() {
            if path.join(&PACKS.metadata_file).is_file() {
                copy_directory(&path, &destination)?;
                log::info_from(MAIN_THREAD, &format!("Included folder pack {name}"));
            }
        } else if path.to_string_lossy().ends_with(ZIP_SUFFIX) {
            fs::copy(&path, &destination).map_err(|error| io_exception(&path, &error))?;
            log::info_from(MAIN_THREAD, &format!("Included zip pack {name}"));
        }
    }
    Ok(())
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| io_exception(destination, &error))?;
    for entry in fs::read_dir(source).map_err(|error| io_exception(source, &error))? {
        let path = entry.map_err(|error| io_exception(source, &error))?.path();
        let target = destination.join(path.file_name().unwrap_or_default());
        if path.is_dir() {
            copy_directory(&path, &target)?;
        } else {
            fs::copy(&path, &target).map_err(|error| io_exception(&path, &error))?;
        }
    }
    Ok(())
}
