use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "cloud-uses";
const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "gamerule advance_time false",
    "time set 6000",
    "tick freeze",
    "summon pig 8.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b}",
    "summon pig 9.5 -60 1.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b}",
    r#"summon area_effect_cloud 8.5 -60 0.5 {Radius:3.0f,RadiusOnUse:-0.5f,DurationOnUse:-20,ReapplicationDelay:10,WaitTime:0,Duration:200,potion_contents:{custom_effects:[{id:"minecraft:speed",duration:100}]}}"#,
    r#"summon area_effect_cloud 8.5 -60 10.5 {Radius:2.0f,RadiusPerTick:0.05f,Duration:60,WaitTime:20,potion_contents:{potion:"minecraft:regeneration"}}"#,
    "summon pig 8.5 -60 10.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b}",
];
const LOOKS: &[&str] = &[
    "data get entity @e[type=area_effect_cloud,limit=1,sort=nearest] Radius",
    "data get entity @e[type=area_effect_cloud,limit=1,sort=nearest] Duration",
    "data get entity @e[type=area_effect_cloud,limit=1,sort=furthest] Radius",
    "execute as @e[type=pig] run data get entity @s active_effects",
];
const CLEARED: &[&str] = &["kill @e[type=!player]", "kill @e[type=item]", "tick unfreeze"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, linger)])
}

fn linger(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for ticks in [5, 10, 15, 30] {
        step_ticks_at_once(session, ticks);
        run(session, LOOKS);
    }
    run(session, CLEARED);
}
