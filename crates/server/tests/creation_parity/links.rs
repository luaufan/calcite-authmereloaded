use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use super::{Case, PACK_META, Vanilla, run_against, startup};

const ALLOWED: &str = "[prefix]outside/pack\n";

fn link(target: &str, at: &Path) {
    fs::create_dir_all(at.parent().expect("links sit in folders")).expect("the scratch dir is writable");
    symlink(target, at).expect("the scratch dir takes links");
}

fn with_linked_world(dir: &Path) {
    fs::create_dir_all(dir.join("real_world")).expect("the scratch dir is writable");
    link("../nowhere", &dir.join("real_world/escape"));
    link("real_world", &dir.join("world"));
}

fn with_linked_pack(dir: &Path) {
    fs::write(dir.join("allowed_symlinks.txt"), ALLOWED).expect("the scratch dir is writable");
    fs::create_dir_all(dir.join("outside/pack/data")).expect("the scratch dir is writable");
    fs::write(dir.join("outside/pack/pack.mcmeta"), PACK_META).expect("the scratch dir is writable");
    link("../nowhere", &dir.join("outside/pack/data/escape"));
    link("outside/pack", &dir.join("world/datapacks/linked"));
}

#[test]
fn linked_world_is_validated_at_its_target() {
    let case = Case { name: "linked-world", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: false };
    run_against(&case, with_linked_world, &startup::MAIN_THREAD, |_, _| Vec::new(), Vanilla::Live);
}

#[test]
fn linked_pack_is_validated_at_its_target() {
    let case = Case { name: "linked-pack", properties: "level-type=flat\nlevel-seed=3\n", args: &[], chunks: false, starts: true };
    run_against(&case, with_linked_pack, &startup::ALL_THREADS, |_, _| Vec::new(), Vanilla::Live);
}
