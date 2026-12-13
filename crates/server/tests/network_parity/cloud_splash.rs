use std::net::SocketAddr;

use super::commands;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::waits::STEP;

const SETTLE_TICKS: u64 = 5;
const LISTEN_TICKS: u64 = 30;

const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 8.5 180 0",
    "tick freeze",
    "setblock 2 -60 4 minecraft:sculk_sensor",
    "summon minecraft:area_effect_cloud 0.5 -61 0.5 {Duration:600,Radius:1.0f}",
    "summon minecraft:area_effect_cloud 4.5 -61 0.5 {Duration:600,Radius:1.0f,Silent:1b}",
];

const FLOOD: &str = "fill 0 -61 0 4 -61 0 minecraft:water";

const READ: &[&str] = &[
    r#"tellraw @s {"nbt":"power","block":"2 -60 4"}"#,
    "kill @e[type=area_effect_cloud]",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), "cloud-splash", &[(OPERATOR, cloud_splash)])
}

fn cloud_splash(session: &mut Session) {
    commands::run(session, SETUP);
    commands::step_ticks_at_once(session, SETTLE_TICKS);
    let sync = commands::synced_command(session, FLOOD, STEP);
    commands::step_ticks_on_sync(session, sync + 1, LISTEN_TICKS);
    commands::run(session, READ);
}
