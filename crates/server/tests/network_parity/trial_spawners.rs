use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_at_once, synced_command};
use super::join::Session;
use super::placement::SETUP;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::spawned::type_id;

pub const GROUP: &str = "trial-spawners";
const SPAWNER: &[&str] = &[
    "difficulty easy",
    "gamerule spawn_mobs true",
    "gamemode survival",
    "scoreboard objectives add align dummy",
    "scoreboard players set #twenty align 20",
];
const ARMED: &str = "scoreboard players set #armed align 1";
const ALIGNING: Duration = Duration::from_millis(2000);
pub const PROPERTIES: &str = "function-permission-level=3\n";
const NORMAL: &[&str] = &[
    r#"setblock 0 -60 4 trial_spawner{target_cooldown_length:40,normal_config:{total_mobs:1f,simultaneous_mobs:1f,total_mobs_added_per_player:0f,simultaneous_mobs_added_per_player:0f,ticks_between_spawn:20,spawn_potentials:[{data:{entity:{id:"minecraft:pig",Pos:[0.5d,-60.0d,7.5d],UUID:[I;5,5,5,1],NoAI:1b,Silent:1b}},weight:1}],loot_tables_to_eject:[{data:"minecraft:blocks/dirt",weight:1}]}}"#,
];
const CHECKS: &[&str] = &[
    "data get block 0 -60 4 registered_players",
    "data get block 0 -60 4 current_mobs",
    "data get block 0 -60 4 total_mobs_spawned",
    "data get block 0 -60 4 spawn_data",
    "data get block 0 -60 4 ejecting_loot_table",
    r#"tellraw @s [{"nbt":"Pos","entity":"@e[type=pig]"},{"nbt":"PersistenceRequired","entity":"@e[type=pig]"}]"#,
];
const OMINOUS: &[&str] = &[
    "setblock 0 -60 4 air",
    r#"setblock 0 -60 4 trial_spawner{target_cooldown_length:40,normal_config:{total_mobs:2f,simultaneous_mobs:1f,total_mobs_added_per_player:0f,simultaneous_mobs_added_per_player:0f,ticks_between_spawn:20,spawn_potentials:[{data:{entity:{id:"minecraft:pig",Pos:[0.5d,-60.0d,7.5d],UUID:[I;5,5,5,1],NoAI:1b,Silent:1b}},weight:1}],loot_tables_to_eject:[{data:"minecraft:blocks/dirt",weight:1}]},ominous_config:{total_mobs:1f,simultaneous_mobs:1f,total_mobs_added_per_player:0f,simultaneous_mobs_added_per_player:0f,ticks_between_spawn:20,spawn_potentials:[{data:{entity:{id:"minecraft:pig",Pos:[1.5d,-60.0d,7.5d],UUID:[I;5,5,5,2],NoAI:1b,Silent:1b}},weight:1}],loot_tables_to_eject:[{data:"minecraft:blocks/dirt",weight:1}],items_to_drop_when_ominous:"minecraft:empty"}}"#,
    "gamemode survival",
];
const OMINOUS_CHECKS: &[&str] = &[
    "data get block 0 -60 4 current_mobs",
    "data get block 0 -60 4 total_mobs_spawned",
    "data get block 0 -60 4 spawn_data",
    r#"tellraw @s [{"nbt":"Pos","entity":"@e[type=pig]"},{"nbt":"UUID","entity":"@e[type=pig]"}]"#,
    "execute if block 0 -60 4 trial_spawner[ominous=true]",
];
const ITEM_SPAWNERS: &[&str] = &[
    r#"summon ominous_item_spawner 4.5 -50 10.5 {item:{id:"minecraft:arrow",count:1},spawn_item_after_ticks:40L}"#,
    r#"summon ominous_item_spawner 6.5 -50 10.5 {item:{id:"minecraft:wind_charge",count:2},spawn_item_after_ticks:40L}"#,
    r#"summon ominous_item_spawner 8.5 -50 10.5 {item:{id:"minecraft:dirt",count:3},spawn_item_after_ticks:41L}"#,
    "data get entity @e[type=ominous_item_spawner,limit=1,sort=nearest] item",
];
const ITEMS_GONE: &[&str] = &["kill @e[type=arrow]", "kill @e[type=wind_charge]", "kill @e[type=item]"];
const SHOOTERS: [&str; 2] = ["minecraft:arrow", "minecraft:wind_charge"];
const OMEN_SCAN: u64 = 40;
const SHOOTING: u64 = 40;
const KILL: &[&str] = &["gamerule mob_drops false", "kill @e[type=pig]", "gamerule mob_drops true"];
const CLEANUP: &[&str] = &[
    "setblock 0 -60 4 air",
    "gamerule spawn_mobs false",
    "gamerule mob_drops false",
    "kill @e[type=cow]",
    "gamerule mob_drops true",
    "kill @e[type=item]",
];
const BROKEN_ENTRIES: &[&str] = &[
    r#"setblock 8 -60 4 trial_spawner{normal_config:{spawn_potentials:[{data:{entity:{id:"minecraft:pig"}},weight:1},{data:{entity:{id:"minecraft:cow"},custom_spawn_rules:{block_light_limit:[0,20]}},weight:1},{data:{entity:{id:"minecraft:sheep"},custom_spawn_rules:5},weight:1},{data:{entity:{id:"minecraft:chicken"},custom_spawn_rules:{sky_light_limit:"dim"}},weight:1},{data:{entity:{id:"minecraft:rabbit"},equipment:{}},weight:1},{data:{entity:{id:"minecraft:goat"},equipment:{loot_table:"Bad Name"}},weight:1},{data:{entity:{id:"minecraft:fox"},equipment:{loot_table:"minecraft:equipment/trial_chamber",slot_drop_chances:"all"}},weight:1},{data:{entity:{id:"minecraft:cat"},equipment:{loot_table:"minecraft:equipment/trial_chamber",slot_drop_chances:0.5f}},weight:1},{data:{entity:{id:"minecraft:bat"},equipment:{loot_table:"minecraft:equipment/trial_chamber",slot_drop_chances:{head:1f,nose:2f,feet:"x"}}},weight:1},{data:{entity:{id:"minecraft:wolf"},custom_spawn_rules:{block_light_limit:[0,7],sky_light_limit:-1}},weight:1}]}}"#,
    "data get block 8 -60 4 normal_config",
    "setblock 8 -60 4 air",
];
const HERD: &str = "summon cow 20.5 -60 20.5 {NoAI:1b,Silent:1b}";
const HERD_SIZE: usize = 10;
const SPAWNING: u64 = 80;
const EJECTING: u64 = 70;
const COOLING: u64 = 30;
const DYING: u64 = 21;

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, run_trial)])
}

fn run_trial(session: &mut Session) {
    session.transcript.mask_hatched = true;
    session.transcript.mask_spawn_times = true;
    session.transcript.scattered_drops = true;
    run(session, SETUP);
    for _ in 0..HERD_SIZE {
        run(session, &[HERD]);
    }
    run(session, SPAWNER);
    synced_command(session, ARMED, ALIGNING);
    run(session, NORMAL);
    step_ticks_at_once(session, SPAWNING);
    run(session, CHECKS);
    run(session, KILL);
    step_ticks_at_once(session, EJECTING);
    run(session, &["gamemode creative"]);
    step_ticks_at_once(session, COOLING);
    run(session, CHECKS);
    turn_ominous(session);
    shoot_items(session);
    run(session, BROKEN_ENTRIES);
    run(session, CLEANUP);
    step_ticks_at_once(session, DYING);
    run(session, &["tick unfreeze"]);
}

fn turn_ominous(session: &mut Session) {
    run(session, OMINOUS);
    step_ticks_at_once(session, SPAWNING);
    run(session, &["effect give @s bad_omen 100 1"]);
    step_ticks_at_once(session, OMEN_SCAN);
    run(session, OMINOUS_CHECKS);
    run(session, &["effect clear @s"]);
    run(session, KILL);
    run(session, &["setblock 0 -60 4 air"]);
}

fn shoot_items(session: &mut Session) {
    session.transcript.scattered_kinds.extend(SHOOTERS.map(type_id));
    session.transcript.hidden_mover_kinds.extend(SHOOTERS.map(type_id));
    run(session, ITEM_SPAWNERS);
    step_ticks_at_once(session, SHOOTING);
    step_ticks_at_once(session, 1);
    run(session, ITEMS_GONE);
}
