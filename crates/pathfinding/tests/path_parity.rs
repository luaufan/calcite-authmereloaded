mod support;

use std::fs;
use std::path::Path;

use calcite_parity::{compare_lines, run_java};
use support::script::run_script;

#[test]
fn path_finding_matches_vanilla() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let script = fs::read_to_string(Path::new(manifest).join("tests/path_scripts.txt")).expect("the path scripts exist");
    let mut ours = Vec::new();
    run_script(&script, &mut ours);
    let vanilla = run_java(manifest, "tests/PathParity.java", &[], script.as_bytes());
    let differing: Vec<_> = vanilla.iter().zip(&ours).filter(|(expected, actual)| expected != actual).collect();
    for (expected, actual) in differing.iter().take(30) {
        println!("vanilla: {expected}\nours:    {actual}");
    }
    println!("{} of {} lines differ", differing.len(), vanilla.len());
    compare_lines(&vanilla, &ours);
}

