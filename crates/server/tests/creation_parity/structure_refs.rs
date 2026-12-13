use std::path::Path;
use std::thread;

use calcite_anvil::{Compression, RegionFile};
use calcite_nbt::{Accounter, Compound, Tag, read_named, write_named};
use calcite_parity::scratch_dir;
use calcite_world::dimension_folder;

use super::{BASE_PROPERTIES, Slot, launch, start_both, startup};

const FORCELOAD: &str = "forceload add 0 0
stop
";

const OVERWORLD: &str = "minecraft:overworld";
const CHUNK: (i32, i32) = (0, 0);
const REFERENCES: [(&str, &[(i32, i32)]); 4] = [
    ("Bad Name", &[(0, 0)]),
    ("calcite:nothing", &[(0, 0)]),
    ("minecraft:village_plains", &[(20, 0), (1, 1)]),
    ("igloo", &[(0, 9), (-9, -2)]),
];
const STARTS: [&str; 2] = ["Bad Name", "calcite:nothing"];

fn chunk_key((x, z): (i32, i32)) -> i64 {
    i64::from(x as u32) | (i64::from(z as u32) << 32)
}

fn with_odd_structures(dir: &Path) {
    let (x, z) = CHUNK;
    let path = dimension_folder(&dir.join("world"), OVERWORLD).join("region").join(format!("r.{}.{}.mca", x >> 5, z >> 5));
    let (mut region, _) = RegionFile::open(&path, Compression::Deflate).expect("the region file opens");
    let bytes = region.read_chunk(x, z).expect("the chunk reads").expect("the spawn chunk is saved");
    let mut chunk = read_named(&bytes, &mut Accounter::unlimited()).expect("the chunk is NBT");
    let mut references = Compound::new();
    for (name, sources) in REFERENCES {
        references.insert(name.to_owned(), Tag::LongArray(sources.iter().copied().map(chunk_key).collect()));
    }
    let mut starts = Compound::new();
    for name in STARTS {
        starts.insert(name.to_owned(), Tag::Compound(Compound::new()));
    }
    let mut structures = Compound::new();
    structures.insert("References".to_owned(), Tag::Compound(references));
    structures.insert("starts".to_owned(), Tag::Compound(starts));
    chunk.insert("structures".to_owned(), Tag::Compound(structures));
    let mut written = Vec::new();
    write_named(&chunk, &mut written);
    region.write_chunk(x, z, &written).expect("the chunk writes");
    region.close().expect("the region file closes");
}

#[test]
fn odd_structure_references() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-structure-refs-vanilla"), scratch_dir("creation-structure-refs-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}level-type=flat\nlevel-seed=3\n"));
    }
    start_both(&dirs, true);
    for dir in &dirs {
        with_odd_structures(dir);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, FORCELOAD));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, FORCELOAD));
    });
    let mut failures = startup::compare(&dirs[0], &dirs[1], &startup::ALL_THREADS);
    failures.extend(startup::compare_after_ready(&dirs[0], &dirs[1], &startup::ALL_THREADS));
    assert!(failures.is_empty(), "odd structure references: {} differences\n{}", failures.len(), failures.join("\n"));
}
