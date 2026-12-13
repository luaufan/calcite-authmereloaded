use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::thread;

use calcite_anvil::{Compression, RegionFile};
use calcite_nbt::{Accounter, Compound, Tag, read_named};
use calcite_parity::scratch_dir;
use calcite_world::dimension_folder;

use super::{BASE_PROPERTIES, Case, PACK_META, Slot, Vanilla, launch, run_against, startup};

const PROPERTIES: &str = "level-seed=5\nlevel-type=minecraft\\:flat\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];
const PACK: &str = "world/datapacks/corners";
const GRAVEL_FUNCTION: &str = r#"{"type":"minecraft:noise","noise":"minecraft:gravel","xz_scale":8.0,"y_scale":8.0}"#;
const GRAVEL: &str = r#""calcite:gravel""#;
const QUARTER: &str = r#""calcite:quarter""#;
const OVERWORLD: &str = "minecraft:overworld";
const FULL: &str = "minecraft:full";
const REGION_CHUNKS: i32 = 32;
const SECTION_BLOCKS: usize = 4096;
const MIN_BITS: u32 = 4;
const SHOWN_BLOCKS: usize = 8;
const FORCED_CHUNKS: usize = 81;
const POSITIONS: [[i32; 2]; 12] = [[0, 0], [20, 4], [40, 12], [60, 10], [10, 50], [8, 60], [55, 55], [-10, -10], [33, 33], [50, 0], [0, 40], [-5, 20]];

fn street_pool(gravel: &str) -> String {
    format!(
        r#"{{"fallback":"minecraft:empty","elements":[{{"weight":1,"element":{{"element_type":"minecraft:single_pool_element","location":"minecraft:village/plains/streets/straight_01","processors":"minecraft:street_plains","projection":"terrain_matching","corner_constraint":[{{"density_function":{gravel},"acceptable_density":[0.0,2.0],"required_corners":[4,8]}},{{"density_function":"minecraft:overworld/continents","acceptable_density":{{"min_inclusive":-2.0,"max_inclusive":2.0}},"corners":"bottom","required_corners":[1,4],"padding":2}}]}}}}]}}"#
    )
}

fn decor_pool(gravel: &str, quarter: &str) -> String {
    format!(
        r#"{{"fallback":"minecraft:empty","elements":[{{"weight":2,"element":{{"element_type":"minecraft:single_pool_element","location":"minecraft:village/plains/plains_lamp_1","processors":"minecraft:empty","projection":"rigid","corner_constraint":[{{"density_function":{gravel},"acceptable_density":[0.0,2.0],"corners":"top","required_corners":2,"padding":1}}]}}}},{{"weight":2,"element":{{"element_type":"minecraft:feature_pool_element","feature":"minecraft:pile_hay","projection":"rigid","corner_constraint":[{{"density_function":{gravel},"acceptable_density":[-2.0,0.1],"required_corners":[4,8]}}]}}}},{{"weight":1,"element":{{"element_type":"minecraft:list_pool_element","elements":[{{"element_type":"minecraft:feature_pool_element","feature":"minecraft:pile_melon","projection":"rigid"}}],"projection":"rigid","corner_constraint":[{{"density_function":{quarter},"acceptable_density":0.25,"required_corners":[8,8]}}]}}}},{{"weight":1,"element":{{"element_type":"minecraft:empty_pool_element"}}}}]}}"#
    )
}

fn write_pack(dir: &Path, street: &str, decor: &str) {
    let pack = dir.join(PACK);
    let pools = pack.join("data/calcite/worldgen/template_pool");
    let village = pack.join("data/minecraft/worldgen/template_pool/village/plains");
    let functions = pack.join("data/calcite/worldgen/density_function");
    for folder in [&pools, &village, &functions] {
        fs::create_dir_all(folder).expect("the scratch dir is writable");
    }
    fs::write(pack.join("pack.mcmeta"), PACK_META).expect("the scratch dir is writable");
    fs::write(functions.join("gravel.json"), GRAVEL_FUNCTION).expect("the scratch dir is writable");
    fs::write(functions.join("quarter.json"), "0.25").expect("the scratch dir is writable");
    fs::write(pools.join("street.json"), street).expect("the scratch dir is writable");
    fs::write(village.join("decor.json"), decor).expect("the scratch dir is writable");
}

fn with_corner_pack(dir: &Path) {
    write_pack(dir, &street_pool(GRAVEL), &decor_pool(GRAVEL, QUARTER));
}

fn with_inline_functions(dir: &Path) {
    write_pack(dir, &street_pool(GRAVEL_FUNCTION), &decor_pool(GRAVEL_FUNCTION, "0.25"));
}

fn scene() -> String {
    let mut scene = String::from("forceload add -48 -48 95 95\n");
    for [x, z] in POSITIONS {
        scene.push_str(&format!("place jigsaw calcite:street minecraft:street 2 {x} -60 {z}\n"));
    }
    scene.push_str("stop\n");
    scene
}

fn section_blocks(section: &Compound) -> Option<(i8, Vec<String>)> {
    let Some(Tag::Byte(y)) = section.get("Y") else {
        return None;
    };
    let Some(Tag::Compound(states)) = section.get("block_states") else {
        return None;
    };
    let Some(Tag::List(palette)) = states.get("palette") else {
        return None;
    };
    let names: Vec<String> = palette.iter().map(|entry| format!("{entry:?}")).collect();
    let indices: Vec<usize> = match states.get("data") {
        Some(Tag::LongArray(data)) => {
            let bits = (usize::BITS - (names.len() - 1).leading_zeros()).max(MIN_BITS) as usize;
            let per_long = u64::BITS as usize / bits;
            (0..SECTION_BLOCKS).map(|index| ((data[index / per_long] as u64 >> ((index % per_long) * bits)) & ((1 << bits) - 1)) as usize).collect()
        }
        _ => vec![0; SECTION_BLOCKS],
    };
    Some((*y, indices.into_iter().map(|index| names[index].clone()).collect()))
}

fn placed_blocks(chunk: &Compound) -> (Vec<(i8, Vec<String>)>, String) {
    let sections = match chunk.get("sections") {
        Some(Tag::List(sections)) => sections
            .iter()
            .filter_map(|section| match section {
                Tag::Compound(section) => section_blocks(section),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    (sections, format!("{:?}", chunk.get("block_entities")))
}

type Placed = (Vec<(i8, Vec<String>)>, String);

fn full_chunks(dir: &Path) -> BTreeMap<(i32, i32), Placed> {
    let folder = dimension_folder(&dir.join("world"), OVERWORLD).join("region");
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(&folder).expect("the world has regions").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let parts: Vec<&str> = name.split('.').collect();
        let [_, region_x, region_z, _] = parts[..] else {
            continue;
        };
        let region = |text: &str| -> i32 { text.parse().expect("region names hold numbers") };
        let (region_x, region_z) = (region(region_x), region(region_z));
        let (mut file, _) = RegionFile::open(&entry.path(), Compression::Deflate).expect("the region file opens");
        for local in 0..REGION_CHUNKS * REGION_CHUNKS {
            let (x, z) = (region_x * REGION_CHUNKS + local % REGION_CHUNKS, region_z * REGION_CHUNKS + local / REGION_CHUNKS);
            let Ok(Some(bytes)) = file.read_chunk(x, z) else {
                continue;
            };
            let chunk = read_named(&bytes, &mut Accounter::unlimited()).expect("the chunk is NBT");
            if chunk.string("status") == Some(FULL) {
                found.insert((x, z), placed_blocks(&chunk));
            }
        }
    }
    found
}

pub(super) fn compare_full_chunks(vanilla: &Path, ours: &Path, least_shared: usize) -> Vec<String> {
    let (left, right) = (full_chunks(vanilla), full_chunks(ours));
    let mut failures = Vec::new();
    let shared = left.keys().filter(|pos| right.contains_key(pos)).count();
    if shared < least_shared {
        let only = |side: &BTreeMap<(i32, i32), Placed>, other: &BTreeMap<(i32, i32), Placed>| -> Vec<(i32, i32)> { side.keys().filter(|pos| !other.contains_key(pos)).copied().collect() };
        failures.push(format!("only {shared} chunks are full on both sides; vanilla alone {:?}, ours alone {:?}", only(&left, &right), only(&right, &left)));
    }
    for (pos, (sections, entities)) in &left {
        let Some((other_sections, other_entities)) = right.get(pos) else {
            continue;
        };
        if entities != other_entities {
            failures.push(format!("chunk {pos:?} block entities differ
  vanilla {entities}
  ours    {other_entities}"));
        }
        for ((y, blocks), (_, other)) in sections.iter().zip(other_sections) {
            let differing: Vec<String> = (0..SECTION_BLOCKS)
                .filter(|&index| blocks[index] != other[index])
                .take(SHOWN_BLOCKS)
                .map(|index| {
                    let at = [pos.0 * 16 + (index & 15) as i32, i32::from(*y) * 16 + (index >> 8) as i32, pos.1 * 16 + ((index >> 4) & 15) as i32];
                    format!("{at:?} vanilla {} ours {}", blocks[index], other[index])
                })
                .collect();
            if !differing.is_empty() {
                failures.push(format!("chunk {pos:?} blocks differ
  {}", differing.join("
  ")));
            }
        }
    }
    failures
}

#[test]
fn corner_constraints_filter_jigsaw_pieces() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-corners-vanilla"), scratch_dir("creation-corners-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
        with_corner_pack(dir);
    }
    let scene = scene();
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, &scene));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, &scene));
    });
    let mut failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    failures.extend(compare_full_chunks(&dirs[0], &dirs[1], FORCED_CHUNKS));
    assert!(failures.is_empty(), "corner constraints: {} differences\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn inline_corner_functions_stop_loading() {
    let case = Case { name: "inline-corners", properties: PROPERTIES, args: &[], chunks: false, starts: false };
    run_against(&case, with_inline_functions, &startup::ALL_THREADS, |_, _| Vec::new(), Vanilla::Live);
}
