use std::path::Path;
use std::thread;

use calcite_anvil::{Compression, RegionFile};
use calcite_nbt::{Accounter, Compound, Tag, read_named, write_named};
use calcite_parity::scratch_dir;
use calcite_world::dimension_folder;

use super::{BASE_PROPERTIES, Slot, launch, start_both, startup};

const LOCATE: &str = "locate structure minecraft:village_snowy
stop
";

const OVERWORLD: &str = "minecraft:overworld";
const STRUCTURE: &str = "minecraft:village_snowy";
const VILLAGE_SPACING: i32 = 34;
const UNFINISHED: &str = "minecraft:structure_starts";

fn data_version(regions: &Path) -> Tag {
    let (mut region, _) = RegionFile::open(&regions.join("r.0.0.mca"), Compression::Deflate).expect("the region file opens");
    let bytes = region.read_chunk(0, 0).expect("the chunk reads").expect("the spawn chunk is saved");
    let chunk = read_named(&bytes, &mut Accounter::unlimited()).expect("the chunk is NBT");
    chunk.get("DataVersion").expect("saved chunks carry a data version").copy()
}

fn unfinished_chunk(version: &Tag, x: i32, z: i32) -> Vec<u8> {
    let mut starts = Compound::new();
    starts.insert(STRUCTURE.to_owned(), Tag::Compound(Compound::new()));
    let mut structures = Compound::new();
    structures.insert("starts".to_owned(), Tag::Compound(starts));
    let mut chunk = Compound::new();
    chunk.insert("DataVersion".to_owned(), version.copy());
    chunk.insert("xPos".to_owned(), Tag::Int(x));
    chunk.insert("zPos".to_owned(), Tag::Int(z));
    chunk.insert("status".to_owned(), Tag::String(UNFINISHED.to_owned()));
    chunk.insert("structures".to_owned(), Tag::Compound(structures));
    let mut written = Vec::new();
    write_named(&chunk, &mut written);
    written
}

fn with_unfinished_starts(dir: &Path) {
    let regions = dimension_folder(&dir.join("world"), OVERWORLD).join("region");
    let version = data_version(&regions);
    let last = (VILLAGE_SPACING - 1) >> 5;
    for region_x in 0..=last {
        for region_z in 0..=last {
            let path = regions.join(format!("r.{region_x}.{region_z}.mca"));
            let (mut region, _) = RegionFile::open(&path, Compression::Deflate).expect("the region file opens");
            for x in (region_x << 5)..((region_x + 1) << 5).min(VILLAGE_SPACING) {
                for z in (region_z << 5)..((region_z + 1) << 5).min(VILLAGE_SPACING) {
                    region.write_chunk(x, z, &unfinished_chunk(&version, x, z)).expect("the chunk writes");
                }
            }
            region.close().expect("the region file closes");
        }
    }
}

#[test]
fn unfinished_chunks_hide_their_starts() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-unfinished-starts-vanilla"), scratch_dir("creation-unfinished-starts-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}level-seed=3\n"));
    }
    start_both(&dirs, true);
    for dir in &dirs {
        with_unfinished_starts(dir);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, LOCATE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, LOCATE));
    });
    let mut failures = startup::compare(&dirs[0], &dirs[1], &startup::ALL_THREADS);
    failures.extend(startup::compare_after_ready(&dirs[0], &dirs[1], &startup::ALL_THREADS));
    assert!(failures.is_empty(), "unfinished structure starts: {} differences\n{}", failures.len(), failures.join("\n"));
}
