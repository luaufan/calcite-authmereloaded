use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "bed-jumps";
const SETUP: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "time set 1000",
    "tp @s 0.5 -60 8.5 180 0",
    "fill -6 -60 -6 6 -58 6 air",
    "setblock 3 -60 0 red_bed[facing=east,part=foot]",
    "setblock 4 -60 0 red_bed[facing=east,part=head]",
    "summon villager 0.5 -60 0.5 {Age:-24000,UUID:[I;7,44,1,1],VillagerData:{type:\"minecraft:plains\",profession:\"minecraft:none\",level:1}}",
];
const LOOK: &str = "data get entity 00000007-0000-002c-0000-000100000001 Pos";
const PLAY: &[&str] = &["tick step 200", LOOK, "tick step 200", LOOK];
const CLEANUP: &[&str] = &["kill 00000007-0000-002c-0000-000100000001", "fill 3 -60 0 4 -60 0 air", "tick unfreeze"];

fn playing(session: &mut Session) {
    run(session, SETUP);
    run(session, PLAY);
    run(session, CLEANUP);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, playing)])
}
