use std::thread;

use calcite_parity::scratch_dir;

use super::{BASE_PROPERTIES, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=1\nlevel-type=minecraft\\:debug_all_block_states\n";
const QUERY: &str = "tick query\nstop\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];

#[test]
fn debug_world_starts_frozen() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-frozen-debug-vanilla"), scratch_dir("creation-frozen-debug-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
    }
    let mut failures = Vec::new();
    for _ in 0..2 {
        thread::scope(|scope| {
            scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, QUERY));
            scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, QUERY));
        });
        failures.extend(startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS));
    }
    assert!(failures.is_empty(), "frozen debug world: {} differences\n{}", failures.len(), failures.join("\n"));
}
