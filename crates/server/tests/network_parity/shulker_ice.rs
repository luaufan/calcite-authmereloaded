use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "shulker-ice";
const LINES: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "setblock 4 -61 0 brittle_ice",
    "summon shulker 4.5 -60 0.5 {NoAI:1b,Silent:1b,AttachFace:0b,UUID:[I;7,43,1,1]}",
    "tick step 40",
    "execute if block 4 -61 0 brittle_ice[age=0]",
    "execute if block 4 -61 0 brittle_ice",
    "kill 00000007-0000-002b-0000-000100000001",
    "setblock 4 -61 0 stone",
    "tick unfreeze",
];

fn sitting(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, sitting)])
}
