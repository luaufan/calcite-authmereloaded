use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "chance-spawns";
const DEATH_TICKS: u64 = 30;
const HATCH_TICKS: u64 = 10;
const SETTLE: Duration = Duration::from_millis(1500);
const OOZED: &str = "function ooze:oozed";
const CRAMMED: &str = "function ooze:crammed";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "difficulty normal",
    "tp @s 0.5 -60 -12.5 0 0",
    "tick freeze",
];
const SLIME_LOOKS: &[&str] = &[
    "execute store result score @s spawns if entity @e[type=slime]",
    "scoreboard players get @s spawns",
    r#"tellraw @s {"nbt":"Pos","entity":"@e[type=slime]"}"#,
    r#"tellraw @s {"nbt":"Rotation","entity":"@e[type=slime]"}"#,
    r#"tellraw @s {"nbt":"Size","entity":"@e[type=slime]"}"#,
    "kill @e[type=slime]",
    "gamerule max_entity_cramming 24",
];
const CHICK_LOOKS: &[&str] = &[
    "execute store result score @s spawns if entity @e[type=chicken]",
    "scoreboard players get @s spawns",
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=chicken]"}"#,
    r#"tellraw @s {"nbt":"Age","entity":"@e[type=chicken]"}"#,
    r#"tellraw @s {"nbt":"Pos","entity":"@e[type=chicken]"}"#,
    "kill @e[type=chicken]",
];
const DISPENSE: &str = "fill -24 -57 10 22 -57 10 redstone_block";
const DONE: &[&str] = &["fill -24 -58 10 22 -57 10 air", "scoreboard objectives remove spawns", "gamerule spawn_mobs true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, spawn_by_chance)])
}

fn eggs() -> Vec<String> {
    ["blue_egg", "brown_egg", "egg"]
        .iter()
        .cycle()
        .zip(-12..12)
        .map(|(item, x)| {
            format!(r#"setblock {} -58 10 dispenser[facing=down]{{Items:[{{Slot:0b,id:"minecraft:{item}",count:1}}]}}"#, x * 2)
        })
        .collect()
}

fn spawn_by_chance(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &["scoreboard objectives add spawns dummy"]);
    let oozed = synced_command(session, OOZED, SETTLE);
    step_ticks_in_phase(session, oozed, DEATH_TICKS);
    run(session, SLIME_LOOKS);
    run(session, &["gamerule max_entity_cramming 1"]);
    let crammed = synced_command(session, CRAMMED, SETTLE);
    step_ticks_in_phase(session, crammed, DEATH_TICKS);
    run(session, SLIME_LOOKS);
    let loaded = eggs();
    run(session, &loaded.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, &[DISPENSE]);
    step_ticks_in_phase(session, crammed, HATCH_TICKS);
    run(session, CHICK_LOOKS);
    run(session, DONE);
}
