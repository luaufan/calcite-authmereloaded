use std::net::SocketAddr;

use std::time::Duration;

use super::commands::{run, step_ticks_at_once, synced_command};
use super::join::Session;
use super::placement::SETUP;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "custom-trials";
const SPAWNING: u64 = 80;
const DYING: u64 = 21;
const HERD: &str = "summon cow 20.5 -60 20.5 {NoAI:1b,Silent:1b}";
const HERD_SIZE: usize = 10;
const SPAWNING_RULES: &[&str] = &[
    "difficulty easy",
    "gamerule spawn_mobs true",
    "gamemode survival",
    "scoreboard objectives add trials dummy",
    "scoreboard players set #twenty trials 20",
];
const ARMED: &str = "scoreboard players set #armed trials 1";
const ALIGNING: Duration = Duration::from_millis(2000);
pub const PROPERTIES: &str = "function-permission-level=3\n";
const SPAWNERS: &[&str] = &[
    r#"setblock 0 -60 4 trial_spawner{target_cooldown_length:40,normal_config:"trials:pigs"}"#,
    r#"setblock 10 -60 4 trial_spawner{normal_config:"minecraft:trial_chamber/breeze/normal"}"#,
];
const CHECKS: &[&str] = &[
    "data get block 0 -60 4 normal_config",
    "data get block 0 -60 4 current_mobs",
    "data get block 0 -60 4 total_mobs_spawned",
    "data get block 10 -60 4 normal_config",
    "data get block 10 -60 4 current_mobs",
    "data get block 10 -60 4 total_mobs_spawned",
    r#"tellraw @s [{"nbt":"Pos","entity":"@e[type=pig]"},{"nbt":"UUID","entity":"@e[type=pig]"}]"#,
];
const KILL: &[&str] = &["gamerule mob_drops false", "kill @e[type=pig]", "gamerule mob_drops true"];
const CLEANUP: &[&str] = &["gamemode creative", "setblock 0 -60 4 air", "setblock 10 -60 4 air", "gamerule spawn_mobs false", "gamerule mob_drops false", "kill @e[type=cow]", "gamerule mob_drops true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, trial)])
}

fn trial(session: &mut Session) {
    session.transcript.mask_hatched = true;
    session.transcript.mask_spawn_times = true;
    run(session, SETUP);
    for _ in 0..HERD_SIZE {
        run(session, &[HERD]);
    }
    run(session, SPAWNING_RULES);
    synced_command(session, ARMED, ALIGNING);
    run(session, SPAWNERS);
    step_ticks_at_once(session, SPAWNING);
    run(session, CHECKS);
    run(session, KILL);
    step_ticks_at_once(session, SPAWNING);
    run(session, CHECKS);
    run(session, KILL);
    run(session, CLEANUP);
    step_ticks_at_once(session, DYING);
    run(session, &["tick unfreeze"]);
}
