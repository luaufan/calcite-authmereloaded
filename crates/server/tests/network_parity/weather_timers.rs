use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "weather-timers";
const RUN_OUT_TICKS: u64 = 60;
const SETUP: &[&str] = &["gamerule random_tick_speed 0", "gamerule natural_health_regeneration false", "tick freeze"];
const TIMERS: [&str; 4] = ["weather rain 30t", "weather thunder 30t", "weather clear 30t", "weather rain 1t"];
const LOOKS: &[&str] = &[
    "execute if predicate {type:\"minecraft:weather_check\",raining:true}",
    "execute if predicate {type:\"minecraft:weather_check\",thundering:true}",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, run_out)])
}

fn run_out(session: &mut Session) {
    run(session, SETUP);
    for timer in TIMERS {
        run(session, &[timer]);
        step_ticks_at_once(session, RUN_OUT_TICKS);
        run(session, LOOKS);
    }
}
