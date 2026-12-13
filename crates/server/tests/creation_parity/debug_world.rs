use std::path::Path;
use std::thread;

use calcite_nbt::{Compound, Tag};
use calcite_parity::scratch_dir;
use calcite_world::ChunkStorage;

use super::{BASE_PROPERTIES, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=1\nlevel-type=minecraft\\:debug_all_block_states\n";
const SCENE: &str = "forceload add -112 -112 111 111
place structure minecraft:village_plains 0 0 0
fill -64 -64 -64 -1 -57 -1 minecraft:air
fill 0 -64 -64 63 -57 -1 minecraft:air
fill -64 -64 0 -1 -57 63 minecraft:air
fill 0 -64 0 63 -57 63 minecraft:air
fill -64 0 -64 -1 7 -1 minecraft:air
fill 0 0 -64 63 7 -1 minecraft:air
fill -64 0 0 -1 7 63 minecraft:air
fill 0 0 0 63 7 63 minecraft:air
stop
";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];
const ENTITIES: &str = "world/dimensions/minecraft/overworld/entities";
const GRID_CHUNKS: std::ops::RangeInclusive<i32> = -7..=-1;
const PER_ENTITY_RANDOM: [&str; 3] = ["UUID", "EggLayTime", "scute_time"];
const ZOMBIE_VILLAGER: &str = "minecraft:zombie_villager";
const SHOWN: usize = 20;

#[test]
fn debug_world_matches_vanilla() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-debug-world-vanilla"), scratch_dir("creation-debug-world-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, SCENE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, SCENE));
    });
    let mut failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    failures.extend(compare_entity_grid(&dirs[0], &dirs[1]));
    assert!(failures.is_empty(), "debug world: {} differences\n{}", failures.len(), failures.join("\n"));
}

fn compare_entity_grid(vanilla: &Path, ours: &Path) -> Vec<String> {
    let (mut left, mut right) = (ChunkStorage::new(vanilla.join(ENTITIES)), ChunkStorage::new(ours.join(ENTITIES)));
    let mut failures = Vec::new();
    for x in GRID_CHUNKS {
        for z in GRID_CHUNKS {
            let (expected, actual) = (saved_entities(&mut left, x, z), saved_entities(&mut right, x, z));
            if expected.len() != actual.len() {
                failures.push(format!("chunk {x},{z} holds {} entities in vanilla and {} in ours", expected.len(), actual.len()));
            }
            for (want, got) in expected.iter().zip(&actual).filter(|(want, got)| want != got) {
                failures.push(format!("chunk {x},{z}\n  vanilla {want}\n  ours    {got}"));
            }
        }
    }
    failures.truncate(SHOWN);
    failures
}

fn saved_entities(storage: &mut ChunkStorage, x: i32, z: i32) -> Vec<String> {
    let chunk = storage.read(x, z).unwrap_or_else(|error| panic!("chunk {x},{z} entities are unreadable: {error}"));
    let entities = chunk.as_ref().and_then(|chunk| chunk.list("Entities")).unwrap_or_default();
    entities
        .iter()
        .filter_map(|entity| match entity {
            Tag::Compound(entity) if entity.boolean("Invulnerable") == Some(true) => Some(normalized(entity).to_string()),
            _ => None,
        })
        .collect()
}

fn normalized(entity: &Compound) -> Compound {
    let mut entity = entity.copy();
    for key in PER_ENTITY_RANDOM {
        entity.remove(key);
    }
    if entity.string("id") == Some(ZOMBIE_VILLAGER)
        && let Some(Tag::Compound(data)) = entity.get_mut("VillagerData")
    {
        data.remove("profession");
    }
    if let Some(Tag::List(attributes)) = entity.get_mut("attributes") {
        attributes.sort_by_key(|attribute| match attribute {
            Tag::Compound(attribute) => attribute.string("id").map(str::to_owned),
            _ => None,
        });
    }
    entity
}
