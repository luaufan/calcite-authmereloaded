use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "struck-copper";
const STRIKE_TICKS: u64 = 40;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 -12.5 0 0",
    "fill -3 -62 -3 3 -61 3 oxidized_copper",
    "fill -1 -61 -1 1 -61 1 weathered_cut_copper",
    "setblock 0 -60 0 oxidized_lightning_rod",
    "fill 17 -62 -3 23 -61 3 weathered_copper",
    "fill 19 -61 -1 21 -61 1 waxed_exposed_copper",
    "fill 37 -61 -3 43 -61 3 exposed_copper",
    "setblock 40 -61 0 waxed_oxidized_copper",
    "tick freeze",
];
const STRIKES: [(&str, &str); 3] = [
    ("peaceful", "summon lightning_bolt 0.5 -59 0.5"),
    ("normal", "summon lightning_bolt 20.5 -60 0.5"),
    ("peaceful", "summon lightning_bolt 40.5 -60 0.5"),
];
const DONE: &[&str] = &[
    "difficulty normal",
    "gamerule natural_health_regeneration true",
    "fill -3 -62 -3 43 -59 3 air",
    "fill -3 -62 -3 43 -62 3 dirt",
    "fill -3 -61 -3 43 -61 3 grass_block",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, strike_copper)])
}

fn strike_copper(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for (difficulty, strike) in STRIKES {
        run(session, &[format!("difficulty {difficulty}").as_str(), strike]);
        step_ticks_at_once(session, STRIKE_TICKS);
    }
    run(session, DONE);
}
