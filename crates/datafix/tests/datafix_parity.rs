mod support;

use std::collections::BTreeMap;

use calcite_parity::Helper;
use support::jobs::{jobs, run};
use support::old_worlds::world;

const SHOWN: usize = 25;

fn documents(lines: &[String]) -> Vec<(String, Vec<String>)> {
    let mut documents: Vec<(String, Vec<String>)> = Vec::new();
    for line in lines {
        match line.strip_prefix("# ") {
            Some(label) => documents.push((label.to_owned(), Vec::new())),
            None => documents.last_mut().expect("a document header first").1.push(line.clone()),
        }
    }
    documents
}

fn shape(line: &str) -> String {
    let path = line.split('=').next().unwrap_or(line);
    let mut out = String::new();
    let mut in_index = false;
    for c in path.chars() {
        match c {
            '[' => {
                in_index = true;
                out.push_str("[]");
            }
            ']' => in_index = false,
            c if !in_index => out.push(c),
            _ => {}
        }
    }
    out
}

fn first_difference<'a>(vanilla: &'a [String], ours: &'a [String]) -> Option<(Option<&'a String>, Option<&'a String>)> {
    let index = (0..vanilla.len().max(ours.len())).find(|&i| vanilla.get(i) != ours.get(i))?;
    Some((vanilla.get(index), ours.get(index)))
}

fn check(version: &str) {
    let world = world(version);
    let jobs = jobs(&world);
    let input: String = jobs.iter().map(|job| job.line() + "\n").collect();
    let vanilla = Helper {
        manifest_dir: env!("CARGO_MANIFEST_DIR"),
        source: "tests/DatafixParity.java",
        args: &[],
        input: input.as_bytes(),
        reads: &[&world],
        writes: &[],
    }
    .run();
    let mut ours = Vec::new();
    for job in &jobs {
        run(job, &mut ours);
    }
    let vanilla = documents(&vanilla);
    let ours: BTreeMap<String, Vec<String>> = documents(&ours).into_iter().collect();
    let mut failures = Vec::new();
    let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
    for (label, expected) in &vanilla {
        let actual = ours.get(label).cloned().unwrap_or_default();
        if let Some((want, got)) = first_difference(expected, &actual) {
            let key = shape(want.or(got).map_or("", String::as_str));
            *shapes.entry(key).or_default() += 1;
            failures.push(format!("{label}\n  vanilla: {}\n  ours:    {}", want.map_or("<end>", String::as_str), got.map_or("<end>", String::as_str)));
        }
    }
    let missing: Vec<&String> = ours.keys().filter(|label| !vanilla.iter().any(|(l, _)| l == *label)).collect();
    let mut report = format!("{version}: {} of {} documents differ, {} extra\n", failures.len(), vanilla.len(), missing.len());
    let mut by_count: Vec<(&String, &usize)> = shapes.iter().collect();
    by_count.sort_by(|a, b| b.1.cmp(a.1));
    for (shape, count) in by_count.iter().take(SHOWN) {
        report.push_str(&format!("  {count:>6} first differ at {shape}\n"));
    }
    for failure in failures.iter().take(SHOWN) {
        report.push_str(failure);
        report.push('\n');
    }
    assert!(failures.is_empty() && missing.is_empty(), "{report}");
    eprintln!("{version}: {} documents match", vanilla.len());
}

#[test]
fn from_26_4() {
    check("26.4");
}

#[test]
fn from_26_3() {
    check("26.3");
}

#[test]
fn from_1_21_4() {
    check("1.21.4");
}

#[test]
fn from_1_20_4() {
    check("1.20.4");
}

#[test]
fn from_1_19_4() {
    check("1.19.4");
}

#[test]
fn from_1_16_5() {
    check("1.16.5");
}

#[test]
fn from_1_8_9() {
    check("1.8.9");
}

#[test]
fn from_1_12_2() {
    check("1.12.2");
}
