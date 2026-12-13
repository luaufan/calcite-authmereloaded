use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "stone-hearts";
const LINES: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "time set 18000",
    "tp @s 0.5 -60 4.5 180 0",
    "setblock 0 -59 0 creaking_heart[axis=y]",
    "setblock 0 -60 0 stone",
    "setblock 0 -58 0 stone",
    "tick step 2",
    "execute if block 0 -59 0 creaking_heart[creaking_heart_state=uprooted]",
    "execute if block 0 -59 0 creaking_heart[creaking_heart_state=awake]",
    "setblock 2 -59 0 creaking_heart[axis=y]",
    "setblock 2 -60 0 stone",
    "setblock 2 -58 0 pale_oak_log[axis=x]",
    "tick step 2",
    "execute if block 2 -59 0 creaking_heart[creaking_heart_state=uprooted]",
    "fill 0 -60 0 2 -58 0 air",
    "tick unfreeze",
];

fn hearts(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hearts)])
}
