use std::net::SocketAddr;

use super::commands::{self, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "frostbites";

const ARENA: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "gamerule advance_time false",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "time set midnight",
    "tick freeze",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 1 -61 -8 24 -61 8 stone",
    "fill 10 -60 4 12 -57 8 glass hollow",
    "fill 11 -59 5 11 -58 7 water",
    "fill 14 -60 -6 14 -60 -4 powder_snow",
];
const STILL: &[&str] = &[
    r#"summon frostbite 6.5 -60 -2.5 {NoAI:1b,UUID:[I;7,26,4,1],Tags:["still"],equipment:{mainhand:{id:"minecraft:ice_ball",count:1}}}"#,
    "damage @e[tag=still,limit=1] 2 minecraft:generic",
    "data get entity @e[tag=still,limit=1] Health",
    "attribute @e[tag=still,limit=1] minecraft:max_health get",
    "attribute @e[tag=still,limit=1] minecraft:movement_speed get",
    "kill @e[tag=still]",
];
const SOAKED: &[&str] = &[
    r#"summon frostbite 11.5 -59 6.5 {NoAI:1b,Silent:1b,UUID:[I;7,26,4,2],Tags:["soaked"]}"#,
    "execute as @e[tag=soaked] run data merge entity @s {DrownedConversionTime:2}",
];
const CONVERTED: &[&str] = &["execute unless entity @e[type=frostbite,tag=soaked]", "execute if entity @e[type=zombie,tag=soaked]", "kill @e[tag=soaked]", "fill 11 -59 5 11 -58 7 air"];
const SNOWED: &[&str] = &[r#"summon frostbite 14.5 -60 -4.5 {NoAI:1b,Silent:1b,UUID:[I;7,26,4,3],Tags:["snowed"],TicksFrozen:200}"#];
const FROZEN: &[&str] = &[
    "execute if entity @e[type=frostbite,tag=snowed]",
    "data get entity @e[tag=snowed,limit=1] TicksFrozen",
    "kill @e[tag=snowed]",
];
const CHILLED: &[&str] = &[
    r#"summon pig 4.5 -60 -6.5 {NoAI:1b,UUID:[I;7,26,4,4],Tags:["chilled"]}"#,
    "effect give @e[tag=chilled] minecraft:freezing 12",
];
const CHILL_CHECKS: &[&str] = &[
    "data get entity @e[tag=chilled,limit=1] TicksFrozen",
    "data get entity @e[tag=chilled,limit=1] Health",
    "kill @e[tag=chilled]",
];
const THROWER: &[&str] = &[
    "gamemode survival",
    r#"summon frostbite 8.5 -60 0.5 {Silent:1b,PersistenceRequired:1b,UUID:[I;7,26,4,5],Tags:["thrower"],equipment:{mainhand:{id:"minecraft:ice_ball",count:1}},attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
];
const AFTER: &[&str] = &["data get entity @s Health", "gamemode creative", "kill @e[tag=thrower]", "kill @e[type=ice_ball]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, bite)])
}

fn bite(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    commands::run(session, ARENA);
    commands::run(session, STILL);
    step_ticks_at_once(session, 25);
    commands::run(session, SOAKED);
    step_ticks_at_once(session, 4);
    commands::run(session, CONVERTED);
    commands::run(session, SNOWED);
    step_ticks_at_once(session, 20);
    commands::run(session, FROZEN);
    commands::run(session, CHILLED);
    step_ticks_at_once(session, 240);
    commands::run(session, CHILL_CHECKS);
    commands::run(session, THROWER);
    step_ticks_at_once(session, 80);
    commands::run(session, AFTER);
}
