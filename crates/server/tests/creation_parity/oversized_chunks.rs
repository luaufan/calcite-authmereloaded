use std::thread;

use calcite_parity::scratch_dir;
use calcite_random::{LegacyRandom, RandomSource};

use super::{BASE_PROPERTIES, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=1\nlevel-type=minecraft\\:flat\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/", "[IO-Worker-"]];
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const BLOCKS: i32 = 64;
const COMMAND_LENGTH: usize = 32_000;
const SEED: i64 = 1_048_576;

fn scene() -> String {
    let mut random = LegacyRandom::new(SEED);
    let mut scene = String::from("forceload add 0 0\n");
    for index in 0..BLOCKS {
        let command: String = (0..COMMAND_LENGTH).map(|_| char::from(ALPHABET[random.next_int_bounded(ALPHABET.len() as i32) as usize])).collect();
        scene.push_str(&format!("setblock {} -60 {} minecraft:command_block{{Command:\"say {command}\"}}\n", index % 16, index / 16));
    }
    scene.push_str("stop\n");
    scene
}

#[test]
fn oversized_chunks_go_to_external_files() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-oversized-vanilla"), scratch_dir("creation-oversized-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
    }
    let scene = scene();
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, &scene));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, &scene));
    });
    let failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    assert!(failures.is_empty(), "oversized chunks: {} differences\n{}", failures.len(), failures.join("\n"));
}
