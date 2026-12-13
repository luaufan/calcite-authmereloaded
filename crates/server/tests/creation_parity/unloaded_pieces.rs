use std::thread;

use calcite_parity::scratch_dir;

use super::corner_constraints::compare_full_chunks;
use super::{BASE_PROPERTIES, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=5\nlevel-type=minecraft\\:flat\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];
const LOADED_CHUNKS: usize = 16;
const SCENE: &str = "forceload add 0 0 31 31
place template minecraft:village/plains/houses/plains_small_house_1 -32 -60 4 clockwise_90
place template minecraft:village/plains/houses/plains_small_house_2 4 -60 -32 counterclockwise_90
place jigsaw minecraft:village/plains/streets minecraft:street 1 0 -60 0
place jigsaw minecraft:village/plains/streets minecraft:street 1 31 -60 31
place jigsaw minecraft:village/plains/streets minecraft:street 1 -32 -60 16
place jigsaw minecraft:village/plains/streets minecraft:street 1 16 -60 63
stop
";

#[test]
fn pieces_load_the_chunks_they_reach() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-unloaded-vanilla"), scratch_dir("creation-unloaded-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, SCENE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, SCENE));
    });
    let mut failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    failures.extend(compare_full_chunks(&dirs[0], &dirs[1], LOADED_CHUNKS));
    assert!(failures.is_empty(), "unloaded pieces: {} differences\n{}", failures.len(), failures.join("\n"));
}
