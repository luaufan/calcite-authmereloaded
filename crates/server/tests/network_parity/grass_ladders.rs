use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::{OPERATOR, uuid_array};
use super::scenario::compare_scenarios;

pub const GROUP: &str = "grass-ladders";
const CLIMB_TICKS: u64 = 5;
const DYING_TICKS: u64 = 25;
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "tick freeze",
    "tp @s 0.5 -60 6.5 180 0",
    "setblock 2 -60 0 short_grass",
];
const FALL: &[&str] = &["damage @e[tag=grassy,limit=1] 100 minecraft:fall"];
const CLEARED: &[&str] = &["setblock 2 -60 0 air", "tick unfreeze"];

fn falls(session: &mut Session) {
    session.transcript.mask_mob_heads = true;
    run(session, FIELD);
    let owner = uuid_array(OPERATOR);
    let pet = format!("summon wolf 2.5 -60 0.5 {{UUID:[I;7,47,1,1],Owner:{owner},Sitting:1b,NoGravity:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"grassy\"]}}");
    run(session, &[&pet]);
    step_ticks_at_once(session, CLIMB_TICKS);
    run(session, FALL);
    step_ticks_at_once(session, DYING_TICKS);
    run(session, CLEARED);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, falls)])
}
