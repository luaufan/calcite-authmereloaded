use std::net::SocketAddr;

use super::commands::{run, step_ticks_on_sync};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "flowing-moisture";
const SETTLE_TICKS: u64 = 60;
const GROW_TICKS: u64 = 100;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "weather clear",
    "time set midnight",
    "tp @s 4.5 -60 4.5 0 0",
    "fill 0 -61 0 7 -61 0 air",
    "setblock 10 -61 1 farmland",
    "tick freeze",
    "setblock 0 -61 0 water",
];
const LOOKS: &[&str] = &["fill 9 -61 0 11 -61 2 stone replace farmland[moisture=7]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, moisten)])
}

fn moisten(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    step_ticks_on_sync(session, session.transcript.time_syncs + 1, SETTLE_TICKS);
    run(session, &["gamerule random_tick_speed 1024"]);
    step_ticks_on_sync(session, session.transcript.time_syncs + 1, GROW_TICKS);
    run(session, &["gamerule random_tick_speed 0"]);
    run(session, LOOKS);
}
