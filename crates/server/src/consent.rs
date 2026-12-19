use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::OnceLock;

use calcite_java::properties as java_properties;

use crate::config::Files;
use crate::log::{self, MAIN_THREAD};

const FILE: &str = "calcite-stats.properties";
const USAGE_STATS: &str = "usage-stats";
const CRASH_REPORTS: &str = "crash-reports";
const EULA_USAGE_STATS: &str = "calcite-usage-stats";
const EULA_CRASH_REPORTS: &str = "calcite-crash-reports";
const EULA_HEADER: &[u8] = b"#Calcite sends nothing to its developers unless you set a line below to true.";

#[derive(Clone, Copy, Default)]
struct Consent {
    usage_stats: bool,
    crash_reports: bool,
}

#[derive(Clone, Copy, Default)]
struct Answers {
    usage_stats: Option<bool>,
    crash_reports: Option<bool>,
}

impl Answers {
    fn complete(self) -> bool {
        self.usage_stats.is_some() && self.crash_reports.is_some()
    }
}

static CONSENT: OnceLock<Consent> = OnceLock::new();

pub fn load(eula: &Path, files: &Files) {
    let path = Path::new(FILE);
    let answers = match fs::read(path) {
        Ok(bytes) => {
            let present = answers(&bytes, USAGE_STATS, CRASH_REPORTS);
            if !present.complete() {
                let separator = if bytes.last().is_some_and(|byte| *byte != b'\n') { "\n" } else { "" };
                save(path, files, &format!("{separator}{}", block(files, Answers::default(), present)), true);
            }
            present
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let eula_bytes = fs::read(eula).unwrap_or_default();
            let carried = answers(&eula_bytes, EULA_USAGE_STATS, EULA_CRASH_REPORTS);
            if save(path, files, &block(files, carried, Answers::default()), !carried.complete()) {
                strip_eula(eula, &eula_bytes);
            }
            carried
        }
        Err(error) => {
            log::warn_from(MAIN_THREAD, &format!("Failed to load {}\n{}", path.display(), calcite_java::file_exception(path, &error)));
            Answers::default()
        }
    };
    CONSENT.get_or_init(|| Consent {
        usage_stats: answers.usage_stats.unwrap_or(false),
        crash_reports: answers.crash_reports.unwrap_or(false),
    });
}

pub fn usage_stats() -> bool {
    CONSENT.get().is_some_and(|consent| consent.usage_stats)
}

pub fn crash_reports() -> bool {
    CONSENT.get().is_some_and(|consent| consent.crash_reports)
}

fn answers(bytes: &[u8], usage_stats: &str, crash_reports: &str) -> Answers {
    let values: HashMap<String, String> = java_properties::parse(&java_properties::decode_latin1(bytes)).unwrap_or_default();
    let answer = |key: &str| values.get(key).map(|value| value.trim().eq_ignore_ascii_case("true"));
    Answers { usage_stats: answer(usage_stats), crash_reports: answer(crash_reports) }
}

fn block(files: &Files, carried: Answers, present: Answers) -> String {
    let mut text: String = files.consent_comments.iter().map(|comment| format!("#{comment}\n")).collect();
    for (key, carried, present) in [
        (USAGE_STATS, carried.usage_stats, present.usage_stats),
        (CRASH_REPORTS, carried.crash_reports, present.crash_reports),
    ] {
        if present.is_none() {
            text.push_str(&format!("{key}={}\n", carried.unwrap_or(false)));
        }
    }
    text
}

fn save(path: &Path, files: &Files, text: &str, asking: bool) -> bool {
    let written = OpenOptions::new().create(true).append(true).open(path).and_then(|mut file| file.write_all(text.as_bytes()));
    match written {
        Ok(()) => {
            if asking {
                log::info_from(MAIN_THREAD, &files.consent_notice);
            }
            true
        }
        Err(error) => {
            log::warn_from(MAIN_THREAD, &format!("Failed to save {}\n{}", path.display(), calcite_java::file_exception(path, &error)));
            false
        }
    }
}

fn strip_eula(eula: &Path, bytes: &[u8]) {
    let mut start = 0;
    let block = bytes.split_inclusive(|byte| *byte == b'\n').find_map(|line| {
        let at = start;
        start += line.len();
        let text = line.trim_ascii();
        let ours = text == EULA_HEADER || text.starts_with(EULA_USAGE_STATS.as_bytes()) || text.starts_with(EULA_CRASH_REPORTS.as_bytes());
        ours.then_some(at)
    });
    let Some(block) = block else {
        return;
    };
    if let Err(error) = fs::write(eula, &bytes[..block]) {
        log::warn_from(MAIN_THREAD, &format!("Failed to save {}\n{}", eula.display(), calcite_java::file_exception(eula, &error)));
    }
}
