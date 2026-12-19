use std::any::Any;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use jiff::fmt::strtime;
use serde::Deserialize;
use calcite_java::ReportedException;

use crate::file_util::filename_date_time;
use crate::usage_stats::{self, CrashFacts};
use crate::system_report::SystemReport;
use crate::{crash_details, log};

const WALKTHROUGH: &str = "A detailed walkthrough of the error, its code path and all known details is as follows:";
const RULE_LENGTH: usize = 87;
const NO_COMMENT: &str = "Witty comment unavailable :(";
const TICK_LOOP_CRASH: &str = "Exception in server tick loop";
const SERVER_THREAD: &str = "Server thread";
pub const TICKING_BLOCK_ENTITY: &str = "Ticking block entity";
pub const TICKING_ENTITY: &str = "Ticking entity";
pub const TICKING_WORLD: &str = "Exception ticking world";
pub const REPORTED: &str = "net.minecraft.ReportedException";
const DESCRIPTION: &str = "Description:";
const THREAD_DETAIL: &str = "Thread:";
const LOCATION_DETAIL: &str = "Location:";
const COUNT_FAILED: &str = "Could not count the crash in Calcite's usage stats";
const RUNTIME_EXCEPTION: &str = "java.lang.RuntimeException";

pub fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

pub fn witty_comment(comments: &[String]) -> &str {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let count = comments.len() as u128;
    if count == 0 {
        return NO_COMMENT;
    }
    &comments[(nanos % count) as usize]
}

pub struct Crash {
    title: Option<&'static str>,
    exception: String,
}

impl Crash {
    pub fn of(panic: &(dyn Any + Send)) -> Crash {
        match ReportedException::of(panic) {
            Some(reported) => Crash { title: Some(reported.title), exception: reported.exception.clone() },
            None => Crash { title: None, exception: format!("{RUNTIME_EXCEPTION}: {}", panic_message(panic)) },
        }
    }

    pub fn trace(&self) -> String {
        match self.title {
            Some(title) => format!("{REPORTED}: {title}\nCaused by: {}", self.exception),
            None => self.exception.clone(),
        }
    }
}

pub fn crash(title: &'static str, exception: String) -> ! {
    ReportedException::throw(title, exception)
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct CrashReports {
    pub header: String,
    pub folder: String,
    pub comments: Vec<String>,
}

impl CrashReports {
    pub fn report(&self, title: &str, exception: &str, panic: Option<&str>, system: &SystemReport) -> String {
        friendly_report(&self.header, witty_comment(&self.comments), title, exception, panic.unwrap_or_default(), system)
    }

    pub fn server_crash(&self, exception: &str) {
        log::error_from(SERVER_THREAD, &format!("Encountered an unexpected exception\n{exception}"));
        self.save(&self.report(TICK_LOOP_CRASH, exception, None, &SystemReport::new()), SERVER_THREAD);
    }

    pub fn server_panic(&self, crash: &Crash, system: &SystemReport) -> String {
        let panic = crash_details::take_panic();
        log::error_from(SERVER_THREAD, &format!("Encountered an unexpected exception\n{}", crash.trace()));
        let report = self.report(crash.title.unwrap_or(TICK_LOOP_CRASH), &crash.exception, panic.as_deref(), system);
        self.save(&report, SERVER_THREAD);
        report
    }

    pub fn save(&self, report: &str, thread: &str) {
        let name = format!("crash-{}-server.txt", filename_date_time());
        let path = Path::new(&self.folder).join(&name);
        match fs::create_dir_all(&self.folder).and_then(|()| fs::write(&path, report)) {
            Ok(()) => {
                let saved = std::path::absolute(&path).unwrap_or(path);
                log::error_from(thread, &format!("This crash report has been saved to: {}", saved.display()));
                crate::embedded::report(&serde_json::json!({"type": "crash", "path": saved.to_string_lossy()}));
            }
            Err(_) => {
                log::error_from(thread, "We were unable to save this crash report to disk.");
                crate::embedded::report(&serde_json::json!({"type": "crash", "path": null}));
            }
        }
        if usage_stats::crash_wanted() {
            let facts = CrashFacts {
                description: detail(report, DESCRIPTION).unwrap_or_default(),
                thread: detail(report, THREAD_DETAIL).unwrap_or(thread),
                location: detail(report, LOCATION_DETAIL).unwrap_or_default(),
            };
            if let Err(error) = usage_stats::send_crash(&facts) {
                log::warn_from(thread, &format!("{COUNT_FAILED}: {error}"));
            }
        }
    }
}

pub fn friendly_report(header: &str, comment: &str, title: &str, exception: &str, details: &str, system: &SystemReport) -> String {
    let time = strtime::format("%Y-%m-%d %H:%M:%S", &calcite_java::time_zone::now()).unwrap_or_default();
    format!(
        "---- {header} ----\n// {comment}\n\nTime: {time}\nDescription: {title}\n\n{exception}\n\n\n{WALKTHROUGH}\n{}\n\n{details}\n{}",
        "-".repeat(RULE_LENGTH),
        system.crash_section()
    )
}

fn detail<'a>(report: &'a str, key: &str) -> Option<&'a str> {
    report.lines().find_map(|line| line.trim().strip_prefix(key)).map(str::trim)
}
