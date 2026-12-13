use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "witch-doses";
const LINES: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 6.5 180 0",
    "fill 1 -61 -1 3 -57 1 glass",
    "fill 2 -60 0 2 -58 0 water",
    "summon witch 2.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;7,45,1,1]}",
    "tick step 80",
    "data get entity 00000007-0000-002d-0000-000100000001 active_effects",
    "kill 00000007-0000-002d-0000-000100000001",
    "fill 1 -61 -1 3 -57 1 air",
    "tick unfreeze",
];

fn drinking(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, drinking)])
}
