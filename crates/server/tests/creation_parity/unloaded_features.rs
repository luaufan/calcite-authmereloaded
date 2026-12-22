use std::fs;
use std::path::Path;
use std::thread;

use calcite_parity::scratch_dir;

use super::corner_constraints::compare_full_chunks;
use super::{BASE_PROPERTIES, PACK_META, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=5\nlevel-type=minecraft\\:flat\ngenerator-settings={\"layers\":[{\"block\":\"minecraft:stone\",\"height\":1}],\"biome\":\"minecraft:plains\"}\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];
const PACK: &str = "world/datapacks/far-reads";
const LOADED_CHUNKS: usize = 4;
const FEATURE: &str = r#"{"type":"minecraft:overlay","features":[{"feature":{"type":"minecraft:simple_block","to_place":{"id":"minecraft:gold_block"}},"placement":[{"type":"minecraft:offset","x":16,"y":0,"z":0},{"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:matching_blocks","offset":[16,-1,0],"blocks":"minecraft:stone"}}]}]}"#;
const SCENE: &str = "forceload add 0 0 31 31
place feature calcite:gold 8 -63 8
place feature calcite:gold 40 -63 8
stop
";

fn write_pack(dir: &Path) {
    let features = dir.join(PACK).join("data/calcite/worldgen/feature");
    fs::create_dir_all(&features).expect("the scratch dir is writable");
    fs::write(features.join("gold.json"), FEATURE).expect("the scratch dir is writable");
    fs::write(dir.join(PACK).join("pack.mcmeta"), PACK_META).expect("the scratch dir is writable");
}

#[test]
fn features_load_the_chunks_they_read() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-far-reads-vanilla"), scratch_dir("creation-far-reads-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
        write_pack(dir);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, SCENE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, SCENE));
    });
    let mut failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    failures.extend(compare_full_chunks(&dirs[0], &dirs[1], LOADED_CHUNKS));
    assert!(failures.is_empty(), "far feature reads: {} differences\n{}", failures.len(), failures.join("\n"));
}
