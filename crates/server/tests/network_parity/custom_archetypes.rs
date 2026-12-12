use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "custom-archetypes";
const SETTLE: Duration = Duration::from_millis(1500);
const SOAK: &str = "function glassy:soak";
const SOAK_TICKS: u64 = 40;
const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 0 0",
    "tick freeze",
    "fill -14 -61 9 -4 -57 15 glass",
    "fill -13 -60 10 -5 -57 14 water",
];
const CUBES: &[&str] = &[
    r#"summon sulfur_cube 0.5 -60 4.5 {NoAI:1b,Size:1,UUID:[I;7,23,1,1],Tags:["glass"],equipment:{body:{id:"minecraft:glass",count:1}}}"#,
    r#"summon sulfur_cube 3.5 -60 4.5 {NoAI:1b,Size:1,UUID:[I;7,23,1,2],Tags:["planks"],equipment:{body:{id:"minecraft:oak_planks",count:1}}}"#,
    r#"summon sulfur_cube -2.5 -60 4.5 {NoAI:1b,Size:1,UUID:[I;7,23,1,3],Tags:["wool"],equipment:{body:{id:"minecraft:white_wool",count:1}}}"#,
    r#"summon sulfur_cube 6.5 -60 4.5 {NoAI:1b,Size:1,UUID:[I;7,23,1,4],Tags:["diamond"],equipment:{body:{id:"minecraft:diamond_block",count:1}}}"#,
    r#"summon sulfur_cube -5.5 -60 4.5 {NoAI:1b,Size:1,UUID:[I;7,23,1,5],Tags:["volatile"],equipment:{body:{id:"minecraft:glowstone",count:1}}}"#,
    "tick step 1",
];
const ATTRIBUTES: [&str; 5] = ["bounciness", "knockback_resistance", "explosion_knockback_resistance", "friction_modifier", "air_drag_modifier"];
const LOOKED_AT: [&str; 5] = ["glass", "planks", "wool", "diamond", "volatile"];
const STRUCK: [&str; 3] = ["glass", "planks", "wool"];
const CONTACT: &[&str] = &[
    r#"summon pig 0.5 -60 8.5 {NoAI:1b,UUID:[I;7,23,1,8],DeathLootTable:"minecraft:empty",Tags:["touched"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    "tick step 1",
    "data merge entity @e[tag=glass,limit=1] {Motion:[0.0d,0.0d,0.0d]}",
    "tp @e[tag=glass] 0.5 -60 8.5",
    "tick step 1",
    "data get entity @e[tag=touched,limit=1] Health",
    "data get entity @e[tag=touched,limit=1] Motion",
    "data get entity @e[tag=touched,limit=1] HurtTime",
];
const SOAKED: &[&str] = &[
    "data get entity @e[tag=floater,limit=1] Pos",
    "data get entity @e[tag=floater,limit=1] Motion",
    "data get entity @e[tag=sinker,limit=1] Pos",
    "data get entity @e[tag=sinker,limit=1] Motion",
];
const PRIMED: &[&str] = &[
    "setblock -5 -60 4 redstone_block",
    "tick step 1",
    "data get entity @e[tag=volatile,limit=1] fuse",
    "data get entity @e[tag=volatile,limit=1] Invulnerable",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, cubes)])
}

fn cubes(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    run(session, SETUP);
    run(session, CUBES);
    let looks: Vec<String> = LOOKED_AT
        .iter()
        .flat_map(|tag| ATTRIBUTES.iter().map(move |attribute| format!("attribute @e[tag={tag},limit=1] minecraft:{attribute} get")))
        .chain(LOOKED_AT.iter().map(|tag| format!("attribute @e[tag={tag},limit=1] minecraft:scale get")))
        .collect();
    run(session, &looks.iter().map(String::as_str).collect::<Vec<_>>());
    let hits: Vec<String> = STRUCK
        .iter()
        .flat_map(|tag| [format!("damage @e[tag={tag},limit=1] 1 minecraft:player_attack by @s"), format!("data get entity @e[tag={tag},limit=1] Motion")])
        .collect();
    run(session, &hits.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, CONTACT);
    let soaked = synced_command(session, SOAK, SETTLE);
    step_ticks_in_phase(session, soaked, SOAK_TICKS);
    run(session, SOAKED);
    run(session, PRIMED);
}
