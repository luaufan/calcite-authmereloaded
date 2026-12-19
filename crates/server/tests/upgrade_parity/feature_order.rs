use std::path::Path;

use calcite_nbt::{Compound, Tag};
use calcite_world::ChunkStorage;

use super::timing::{OVERWORLD_REGIONS, TICK_LISTS, regions};

const MIN_SECTION: i32 = -4;
const FULL_SKY: i8 = -1;

pub fn mask(dir: &Path) {
    rewrite(dir, |chunk| {
        mask_sections(chunk);
        mask_post_processing(chunk);
        sort_post_processing(chunk);
        mask_ticks(chunk);
    });
}

pub fn mask_light_races(dir: &Path) {
    rewrite(dir, |chunk| {
        if let Some(Tag::List(sections)) = chunk.get_mut("sections") {
            for section in sections.iter_mut() {
                if let Tag::Compound(section) = section {
                    section.remove("BlockLight");
                }
            }
        }
        sort_post_processing(chunk);
    });
}

fn sort_post_processing(chunk: &mut Compound) {
    let Some(Tag::List(lists)) = chunk.get_mut("PostProcessing") else { return };
    for list in lists.iter_mut() {
        if let Tag::List(marks) = list {
            marks.sort_by_key(|mark| match mark {
                Tag::Short(packed) => *packed,
                _ => 0,
            });
        }
    }
}

fn rewrite(dir: &Path, mask: impl Fn(&mut Compound)) {
    let folder = dir.join(OVERWORLD_REGIONS);
    let mut storage = ChunkStorage::new(folder.clone());
    for (region_x, region_z) in regions(&folder) {
        for local in 0..1024 {
            let (x, z) = (region_x * 32 + local % 32, region_z * 32 + local / 32);
            let Ok(Some(mut chunk)) = storage.read(x, z) else { continue };
            mask(&mut chunk);
            storage.write(x, z, &chunk).expect("the chunk can be written");
        }
    }
    storage.close().expect("the regions close");
}

fn mask_sections(chunk: &mut Compound) {
    let Some(Tag::List(sections)) = chunk.get_mut("sections") else { return };
    for section in sections.iter_mut() {
        let Tag::Compound(section) = section else { continue };
        if section.byte("Y").is_some_and(|y| y < 0) {
            for key in ["block_states", "BlockLight", "SkyLight"] {
                section.remove(key);
            }
        }
        if uniform(section, "SkyLight", FULL_SKY) {
            section.remove("SkyLight");
        }
        if uniform(section, "BlockLight", 0) {
            section.remove("BlockLight");
        }
    }
}

fn uniform(section: &Compound, key: &str, value: i8) -> bool {
    matches!(section.get(key), Some(Tag::ByteArray(bytes)) if bytes.iter().all(|&byte| byte == value))
}

fn mask_post_processing(chunk: &mut Compound) {
    let Some(Tag::List(lists)) = chunk.get_mut("PostProcessing") else { return };
    for (index, list) in lists.iter_mut().enumerate() {
        if (index as i32) + MIN_SECTION < 0
            && let Tag::List(marks) = list
        {
            marks.clear();
        }
    }
}

fn mask_ticks(chunk: &mut Compound) {
    let mut lists: Vec<(&str, Vec<Compound>)> = Vec::new();
    for list in TICK_LISTS {
        let Some(Tag::List(ticks)) = chunk.get(list) else { continue };
        let kept = ticks
            .iter()
            .filter_map(|tick| match tick {
                Tag::Compound(tick) if tick.int("y").is_some_and(|y| y >= 0) => Some(tick.copy()),
                _ => None,
            })
            .collect();
        lists.push((list, kept));
    }
    let earliest = lists.iter().flat_map(|(_, ticks)| ticks.iter().filter_map(|tick| tick.int("t"))).min().unwrap_or(0);
    for (list, mut ticks) in lists {
        for tick in &mut ticks {
            if let Some(delay) = tick.int("t") {
                tick.insert("t".to_owned(), Tag::Int(delay - earliest));
            }
        }
        ticks.sort_by_key(key);
        if let Some(Tag::List(saved)) = chunk.get_mut(list) {
            saved.clear();
            saved.extend(ticks.into_iter().map(Tag::Compound));
        }
    }
}

fn key(tick: &Compound) -> (String, [i32; 5]) {
    let id = match tick.get("i") {
        Some(Tag::String(id)) => id.clone(),
        _ => String::new(),
    };
    (id, ["x", "y", "z", "t", "p"].map(|field| tick.int(field).unwrap_or(0)))
}
