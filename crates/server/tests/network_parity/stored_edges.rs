use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "stored-edges";

const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode survival",
    "gamerule advance_time false",
    "gamerule natural_health_regeneration false",
    "gamerule random_tick_speed 0",
    "time set 6000",
    "tick freeze",
];

const HOPPER: &[&str] = &[
    "setblock 0 -61 -6 chest",
    r#"setblock 0 -60 -6 hopper{TransferCooldown:-2147483648,Items:[{Slot:0b,id:"minecraft:stick",count:2}]}"#,
];
const HOPPER_LOOKS: &[&str] = &["data get block 0 -60 -6 TransferCooldown", "data get block 0 -60 -6 Items", "data get block 0 -61 -6 Items"];
const HOPPER_GONE: &[&str] = &["setblock 0 -60 -6 air", "setblock 0 -61 -6 air"];

const CLOUD: &[&str] = &[
    r#"summon area_effect_cloud 0.5 -60 20.5 {Radius:32.0f,RadiusPerTick:0.5f,Duration:40,WaitTime:0,potion_contents:{custom_effects:[{id:"minecraft:speed",duration:100}]}}"#,
    "summon pig 32.7 -60 20.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b}",
];
const CLOUD_LOOKS: &[&str] = &[
    "data get entity @e[type=area_effect_cloud,limit=1] Radius",
    "execute as @e[type=pig] run data get entity @s active_effects",
];
const CLOUD_GONE: &[&str] = &["kill @e[type=!player]", "effect clear @s"];

const CONDUIT: &[&str] = &[
    "fill 2 -60 -3 8 -54 3 glass",
    "fill 3 -59 -2 7 -55 2 water",
    "fill 5 -59 -2 5 -55 2 prismarine",
    "fill 5 -58 -1 5 -56 1 water",
    "fill 3 -57 -2 7 -57 2 prismarine",
    "fill 4 -57 -1 6 -57 1 water",
    "fill 3 -59 0 7 -55 0 prismarine",
    "fill 4 -58 0 6 -56 0 water",
    "setblock 5 -57 0 conduit[waterlogged=true]{Target:[I;-982590778,288635462,-1486187044,-1744291595]}",
];
const CONDUIT_LOOKS: &[&str] = &["data get block 5 -57 0 Target", "data get entity @s Health"];
const CONDUIT_GONE: &[&str] = &["setblock 5 -57 0 glass"];
const CONDUIT_PULSE_TICKS: u64 = 40;
const HURT_TICKS: u64 = 20;
const DEATH_TICKS: u64 = 21;

const CLEARED: &[&str] = &["kill @e[type=!player]", "tick unfreeze"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, edges)])
}

fn edges(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, HOPPER);
    for ticks in [1, 5] {
        step_ticks_at_once(session, ticks);
        run(session, HOPPER_LOOKS);
    }
    run(session, HOPPER_GONE);
    run(session, CLOUD);
    step_ticks_at_once(session, 5);
    run(session, CLOUD_LOOKS);
    run(session, CLOUD_GONE);
    step_ticks_at_once(session, DEATH_TICKS);
    run(session, CONDUIT);
    step_ticks_at_once(session, CONDUIT_PULSE_TICKS);
    run(session, CONDUIT_LOOKS);
    run(session, CONDUIT_GONE);
    step_ticks_at_once(session, HURT_TICKS);
    run(session, CLEARED);
}
