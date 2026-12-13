use std::fs;
use std::path::Path;
use std::thread;

use calcite_parity::scratch_dir;

use super::{BASE_PROPERTIES, Slot, launch, startup};

const PACK: &str = "world/datapacks/broken";
const META: &str = "{\"pack\": {\"description\": \"Broken world registry entries\", \"min_format\": 121, \"max_format\": 121}}\n";
const PROPERTIES: &str = "level-type=flat\nlevel-seed=3\n";

const BROKEN_FILES: [(&str, &str); 20] = [
    ("data/broken/damage_type/syntax.json", "{\"message_id\": \"syntax\",\n"),
    ("data/broken/damage_type/missing.json", "{\"message_id\": \"missing\", \"exhaustion\": 0.1}\n"),
    ("data/broken/damage_type/scaling.json", "{\"message_id\": \"scaling\", \"scaling\": \"sometimes\", \"exhaustion\": \"lots\"}\n"),
    ("data/broken/jukebox_song/range.json", "{\"sound_event\": \"minecraft:music_disc.cat\", \"description\": \"x\", \"length_in_seconds\": 0, \"comparator_output\": 16}\n"),
    ("data/broken/jukebox_song/sound.json", "{\"sound_event\": \"broken:nothing\", \"description\": \"x\", \"length_in_seconds\": 3, \"comparator_output\": 1}\n"),
    ("data/broken/painting_variant/size.json", "{\"width\": 17, \"height\": 0, \"asset_id\": \"Not Valid\"}\n"),
    ("data/broken/instrument/negative.json", "{\"sound_event\": {\"range\": 3}, \"use_duration\": -1, \"range\": 5, \"durability_damage\": -2, \"description\": \"x\"}\n"),
    ("data/broken/banner_pattern/list.json", "[1, 2]\n"),
    ("data/broken/chat_type/parameters.json", "{\"chat\": {\"translation_key\": \"k\", \"parameters\": [\"sender\", \"nobody\"]}, \"narration\": {\"translation_key\": 5, \"parameters\": []}}\n"),
    ("data/broken/enchantment/tool.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:damage\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {}}}]}}\n"),
    ("data/broken/enchantment/nested.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:item_damage\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:location_check\"}}, {\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}}, {\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:all_of\", \"terms\": [{\"type\": \"minecraft:weather_check\"}, {\"type\": \"minecraft:inverted\", \"term\": {\"type\": \"minecraft:killed_by_player\"}}]}}], \"minecraft:hit_block\": [{\"effect\": {\"type\": \"minecraft:ignite\", \"duration\": 1}, \"requirements\": {\"type\": \"minecraft:match_block\", \"blocks\": \"minecraft:stone\"}}, {\"effect\": {\"type\": \"minecraft:ignite\", \"duration\": 1}, \"requirements\": {\"type\": \"minecraft:survives_explosion\"}}]}}\n"),
    ("data/broken/enchantment/numbers.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:tick\": [{\"effect\": {\"type\": \"minecraft:ignite\", \"duration\": 1}, \"requirements\": {\"type\": \"minecraft:int_value_check\", \"value\": {\"type\": \"minecraft:score\", \"target\": \"attacker\", \"score\": \"s\"}, \"test\": {\"min\": {\"type\": \"minecraft:add\", \"inputs\": []}, \"max\": 3}}}, {\"effect\": {\"type\": \"minecraft:ignite\", \"duration\": 1}, \"requirements\": {\"type\": \"minecraft:float_value_check\", \"value\": {\"type\": \"minecraft:enchantment_level\", \"amount\": 1}, \"test\": {\"type\": \"minecraft:conditional\", \"condition\": {\"type\": \"minecraft:enchantment_active_check\", \"active\": true}, \"on_true\": 1}}}]}}\n"),
    ("data/broken/enchantment/unknown_predicate.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:block_experience\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {\"predicates\": {\"broken:nothing\": {}}}}}]}}\n"),
    ("data/broken/enchantment/bad_damage.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:block_experience\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {\"predicates\": {\"minecraft:damage\": {\"damage\": \"lots\", \"durability\": {\"min\": 5, \"max\": 1}}}}}}]}}\n"),
    ("data/broken/enchantment/bad_present.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:block_experience\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {\"predicates\": {\"minecraft:unbreakable\": 3}}}}]}}\n"),
    ("data/broken/enchantment/bad_nested.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:block_experience\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {\"predicates\": {\"minecraft:container\": {\"items\": {\"contains\": [{\"predicates\": {\"minecraft:firework_explosion\": {\"shape\": \"cube\"}}}], \"count\": [{\"test\": {}}]}}, \"minecraft:trim\": {\"material\": \"broken:no_material\"}, \"minecraft:attribute_modifiers\": {\"modifiers\": {\"contains\": [{\"operation\": \"divide\", \"slot\": \"tail\", \"attribute\": \"broken:no_attribute\"}]}}, \"minecraft:written_book_content\": {\"author\": 4}}}}}]}}\n"),
    ("data/broken/enchantment/bad_key.json", "{\"description\": \"x\", \"supported_items\": \"minecraft:stick\", \"weight\": 1, \"max_level\": 1, \"min_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"max_cost\": {\"base\": 1, \"per_level_above_first\": 0}, \"anvil_cost\": 1, \"slots\": [\"mainhand\"], \"effects\": {\"minecraft:block_experience\": [{\"effect\": {\"type\": \"minecraft:add\", \"value\": 1}, \"requirements\": {\"type\": \"minecraft:match_tool\", \"predicate\": {\"predicates\": {\"Bad Key\": {}}}}}]}}\n"),
    ("data/broken/trial_spawner/entity.json", "{\"spawn_potentials\": [{\"data\": {\"entity\": 5}, \"weight\": 1}, {\"data\": {\"entity\": \"minecraft:zombie\"}, \"weight\": 1}, {\"data\": {\"entity\": [1, 2]}, \"weight\": 1}]}\n"),
    ("data/broken/trial_spawner/slots.json", "{\"spawn_potentials\": [{\"data\": {\"entity\": {\"id\": \"minecraft:zombie\"}, \"equipment\": {\"loot_table\": \"minecraft:x\", \"slot_drop_chances\": {\"tail\": 1.0, \"head\": \"x\", \"feet\": 0.5}}}, \"weight\": 1}]}\n"),
    ("data/broken/trial_spawner/chance.json", "{\"spawn_potentials\": [{\"data\": {\"entity\": {\"id\": \"minecraft:zombie\"}, \"equipment\": {\"loot_table\": \"minecraft:x\", \"slot_drop_chances\": \"all\"}}, \"weight\": 1}]}\n"),
];

const BROKEN_TAGS: [(&str, &str); 5] = [
    ("data/broken/tags/damage_type/bad.json", "{\"values\": [\"broken:nothing\", {\"id\": \"broken:optional\", \"required\": false}, \"minecraft:generic\"]}\n"),
    ("data/minecraft/tags/damage_type/is_fire.json", "{\"values\": [\"broken:also_missing\"]}\n"),
    ("data/broken/tags/villager_trade/bad.json", "{\"values\": [\"broken:no_trade\"]}\n"),
    ("data/broken/tags/worldgen/structure/bad.json", "{\"values\": [\"broken:no_structure\", \"minecraft:village_plains\"]}\n"),
    ("data/broken/tags/worldgen/world_preset/fine.json", "{\"values\": [{\"id\": \"broken:no_preset\", \"required\": false}]}\n"),
];

const WIDE_FEATURES: [(&str, &str); 7] = [
    ("data/broken/worldgen/placed_feature/far.json", "{\"feature\": \"minecraft:void_start_platform\", \"placement\": [{\"type\": \"minecraft:offset\", \"x\": 16, \"y\": 0, \"z\": 0}, {\"type\": \"minecraft:offset\", \"x\": 16, \"y\": 0, \"z\": 0}, {\"type\": \"minecraft:in_square\"}]}\n"),
    ("data/broken/worldgen/placed_feature/near.json", "{\"feature\": \"minecraft:void_start_platform\", \"placement\": [{\"type\": \"minecraft:in_square\"}, {\"type\": \"minecraft:cuboid\", \"xz_size\": 16, \"y_size\": 1}]}\n"),
    ("data/broken/worldgen/placed_feature/behind.json", "{\"feature\": \"minecraft:void_start_platform\", \"placement\": [{\"type\": \"minecraft:offset\", \"x\": -16, \"y\": 0, \"z\": {\"type\": \"minecraft:uniform\", \"min_inclusive\": -16, \"max_inclusive\": 3}}, {\"type\": \"minecraft:offset\", \"x\": -16, \"y\": 0, \"z\": -1}]}\n"),
    ("data/broken/worldgen/placed_feature/fixed.json", "{\"feature\": \"minecraft:void_start_platform\", \"placement\": [{\"type\": \"minecraft:offset\", \"x\": 16, \"y\": 0, \"z\": 16}, {\"type\": \"minecraft:fixed_placement\", \"positions\": [[3, 0, 40], [-1, 5, 2]]}]}\n"),
    ("data/broken/tags/worldgen/placed_feature/behind.json", "{\"values\": [\"broken:near\", \"broken:behind\"]}\n"),
    ("data/broken/worldgen/biome/wide.json", "{\"has_precipitation\": false, \"temperature\": 0.5, \"downfall\": 0.5, \"effects\": {\"water_color\": \"#3f76e4\"}, \"carvers\": [], \"features\": [[\"broken:near\", \"broken:far\", {\"feature\": \"minecraft:void_start_platform\", \"placement\": [{\"type\": \"minecraft:randomly_selected\", \"placements\": [{\"type\": \"minecraft:in_square\"}, {\"type\": \"minecraft:offset\", \"x\": -20, \"y\": 0, \"z\": 0}]}]}], \"#broken:behind\"]}\n"),
    ("data/broken/worldgen/biome/again.json", "{\"attributes\": {\"minecraft:gameplay/natural_mob_spawns\": {\"argument\": {\"spawn_costs\": {}, \"spawns_by_category\": {\"monster\": [{\"type\": \"minecraft:zombie\", \"weight\": 5, \"count\": 2}, {\"type\": \"minecraft:husk\", \"weight\": 0, \"minCount\": 3, \"maxCount\": 1}]}}, \"modifier\": \"overlay\"}}, \"has_precipitation\": false, \"temperature\": 0.5, \"downfall\": 0.5, \"effects\": {\"water_color\": \"#3f76e4\"}, \"carvers\": [], \"features\": [[\"broken:far\", \"broken:fixed\"], [], [\"broken:behind\", \"broken:near\"]]}\n"),
];

fn broken_pack(dir: &Path, files: &[(&str, &str)]) {
    let pack = dir.join(PACK);
    fs::create_dir_all(&pack).expect("the pack folder can be created");
    fs::write(pack.join("pack.mcmeta"), META).expect("pack.mcmeta can be written");
    for (file, text) in files {
        let path = pack.join(file);
        fs::create_dir_all(path.parent().expect("pack files sit in folders")).expect("pack folders can be created");
        fs::write(path, text).expect("pack files can be written");
    }
}

#[test]
fn broken_world_registry_files() {
    let _slot = Slot::take();
    let vanilla_dir = scratch_dir("creation-broken-registries-vanilla");
    let our_dir = scratch_dir("creation-broken-registries-ours");
    let properties = format!("{BASE_PROPERTIES}{PROPERTIES}");
    for dir in [&vanilla_dir, &our_dir] {
        launch::prepare(dir, &properties);
        broken_pack(dir, &BROKEN_FILES);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_stop(launch::vanilla(&vanilla_dir, &["nogui"]), &vanilla_dir, "vanilla", false));
        scope.spawn(|| launch::start_and_stop(launch::ours(&our_dir, &["nogui"]), &our_dir, "our server", false));
    });
    let failures = startup::compare(&vanilla_dir, &our_dir, &startup::ALL_THREADS);
    assert!(failures.is_empty(), "broken registries: {} differences\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn broken_world_registry_tags() {
    let _slot = Slot::take();
    let vanilla_dir = scratch_dir("creation-broken-tags-vanilla");
    let our_dir = scratch_dir("creation-broken-tags-ours");
    let properties = format!("{BASE_PROPERTIES}{PROPERTIES}");
    for dir in [&vanilla_dir, &our_dir] {
        launch::prepare(dir, &properties);
        broken_pack(dir, &BROKEN_TAGS);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_stop(launch::vanilla(&vanilla_dir, &["nogui"]), &vanilla_dir, "vanilla", false));
        scope.spawn(|| launch::start_and_stop(launch::ours(&our_dir, &["nogui"]), &our_dir, "our server", false));
    });
    let failures = startup::compare(&vanilla_dir, &our_dir, &startup::ALL_THREADS);
    assert!(failures.is_empty(), "broken registry tags: {} differences\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn wide_biome_feature_domains() {
    let _slot = Slot::take();
    let vanilla_dir = scratch_dir("creation-wide-features-vanilla");
    let our_dir = scratch_dir("creation-wide-features-ours");
    let properties = format!("{BASE_PROPERTIES}{PROPERTIES}");
    for dir in [&vanilla_dir, &our_dir] {
        launch::prepare(dir, &properties);
        broken_pack(dir, &WIDE_FEATURES);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_stop(launch::vanilla(&vanilla_dir, &["nogui"]), &vanilla_dir, "vanilla", false));
        scope.spawn(|| launch::start_and_stop(launch::ours(&our_dir, &["nogui"]), &our_dir, "our server", false));
    });
    let failures = startup::compare(&vanilla_dir, &our_dir, &startup::ALL_THREADS);
    assert!(failures.is_empty(), "wide biome features: {} differences\n{}", failures.len(), failures.join("\n"));
}
