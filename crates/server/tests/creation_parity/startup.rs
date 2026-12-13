use std::fs;
use std::path::Path;

use super::launch::STDOUT_LOG;

const READY: &str = "]: Done (";
const TIMING_DEPENDENT: [&str; 1] = ["Preparing spawn area: "];
const LEVEL_SAVE: &str = "Saving chunks for level";
const ELAPSED: &str = "Time elapsed: ";
const LOCATING: &str = "]: Locating element ";
const TOOK: &str = " took ";
const CRASH_REPORT: &str = "This crash report has been saved to: ";
const CAUGHT_THREAD: &str = "Caught exception in thread Thread[";
const WORKER: &str = "[Worker-Main-";
const IO_WORKER: &str = "[IO-Worker-";
const OVERSIZED: &str = "]: Saving oversized chunk ";
const BYTES: &str = " bytes) ";
const LOCAL_SERVICES: &str = "discoveryUrl=http://127.0.0.1:";
const OWN_FOLDER: &str = "<dir>";
const STACK_FRAME: &str = "\tat ";
const STACK_ELLIPSIS: &str = "\t... ";
const TIME_PREFIX: usize = 11;

pub const LOADING: &[&str] = &["[main/", "[Worker-Main/"];
pub const ALL_THREADS: [&[&str]; 2] = [LOADING, &["[Server thread/"]];
pub const MAIN_THREAD: [&[&str]; 1] = [LOADING];

pub fn compare(vanilla: &Path, ours: &Path, groups: &[&[&str]]) -> Vec<String> {
    compare_records(records(vanilla, Part::Startup), records(ours, Part::Startup), groups)
}

pub fn compare_after_ready(vanilla: &Path, ours: &Path, groups: &[&[&str]]) -> Vec<String> {
    compare_records(records(vanilla, Part::Running), records(ours, Part::Running), groups)
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Startup,
    Running,
}

fn compare_records(vanilla: Vec<String>, ours: Vec<String>, groups: &[&[&str]]) -> Vec<String> {
    let mut failures = Vec::new();
    for &group in groups {
        let pick = |records: &[String]| {
            records.iter().filter(|record| group.iter().any(|thread| record.starts_with(thread))).cloned().collect::<Vec<_>>()
        };
        let (left, right) = (pick(&vanilla), pick(&ours));
        if left != right {
            failures.push(format!(
                "the console of {}..] differs\n  vanilla:\n    {}\n  ours:\n    {}",
                group.join("..] and "),
                left.join("\n    "),
                right.join("\n    ")
            ));
        }
    }
    failures
}

fn records(dir: &Path, part: Part) -> Vec<String> {
    let text = fs::read_to_string(dir.join(STDOUT_LOG)).unwrap_or_default();
    let mut records: Vec<String> = Vec::new();
    for line in text.lines() {
        if is_record(line) {
            if records.last().is_some_and(|last| last.contains(READY)) {
                if part == Part::Startup {
                    break;
                }
                records.clear();
            }
            records.push(normalize(&line[TIME_PREFIX..]).replace(&*dir.to_string_lossy(), OWN_FOLDER));
        } else if !line.starts_with(STACK_FRAME) && !line.starts_with(STACK_ELLIPSIS)
            && let Some(last) = records.last_mut()
        {
            last.push('\n');
            last.push_str(&line.replace(&*dir.to_string_lossy(), OWN_FOLDER));
        }
    }
    records.retain(|record| !TIMING_DEPENDENT.iter().any(|skipped| record.contains(skipped)));
    for run in records.chunk_by_mut(|left, right| left.contains(LEVEL_SAVE) && right.contains(LEVEL_SAVE)) {
        run.sort_unstable();
    }
    records
}

fn is_record(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() > TIME_PREFIX && bytes[0] == b'[' && bytes[3] == b':' && bytes[6] == b':' && bytes[9] == b']' && bytes[10] == b' '
}

fn normalize(record: &str) -> String {
    let mut record = record.to_owned();
    if let Some(rest) = record.strip_prefix(WORKER)
        && let Some(slash) = rest.find('/')
    {
        record = format!("[Worker-Main{}", &rest[slash..]);
    }
    if let Some(rest) = record.strip_prefix(IO_WORKER)
        && let Some(slash) = rest.find('/')
    {
        record = format!("[IO-Worker{}", &rest[slash..]);
    }
    if record.contains(OVERSIZED)
        && let Some(end) = record.find(BYTES)
        && let Some(start) = record[..end].rfind('(')
    {
        record.replace_range(start + 1..end, "<n>");
    }
    if let Some(start) = record.find(ELAPSED) {
        record.replace_range(start + ELAPSED.len().., "<n> ms");
    }
    if record.contains(LOCATING)
        && let Some(start) = record.rfind(TOOK)
    {
        record.replace_range(start + TOOK.len().., "<n> ms");
    }
    if let Some(start) = record.find(CAUGHT_THREAD)
        && let Some(end) = record[start..].find(']')
    {
        record.replace_range(start + CAUGHT_THREAD.len()..start + end, "<thread>");
    }
    if let Some(start) = record.find(CRASH_REPORT) {
        record.replace_range(start + CRASH_REPORT.len().., "<path>");
    }
    if let Some(start) = record.find(LOCAL_SERVICES) {
        let port = start + LOCAL_SERVICES.len();
        let digits = record[port..].bytes().take_while(u8::is_ascii_digit).count();
        record.replace_range(port..port + digits, "<port>");
    }
    if let Some(start) = record.find(READY) {
        record.replace_range(start + READY.len().., "<seconds>)! For help, type \"help\"");
    }
    record
}
