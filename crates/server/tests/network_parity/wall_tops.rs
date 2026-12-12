use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "wall-tops";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "setblock 0 -60 4 cobblestone_wall[east=low,up=true]",
    "setblock 1 -60 4 cobblestone_wall[east=low,west=low,up=false]",
    "setblock 2 -60 4 cobblestone_wall[west=low,up=true]",
    "setblock 1 -60 6 cobblestone_wall[north=low,south=low,up=false]",
    "setblock 1 -60 5 cobblestone_wall[south=low,up=true]",
    "setblock 1 -60 7 cobblestone_wall[north=low,up=true]",
];
const TOPS: &[&str] = &[
    "setblock 1 -59 4 honey_block",
    "setblock 1 -59 6 honey_block",
    "execute if block 1 -60 4 cobblestone_wall[east=tall,west=tall]",
    "execute if block 1 -60 6 cobblestone_wall[north=tall,south=tall,up=false]",
    "setblock 1 -59 4 stone",
    "setblock 1 -59 6 air",
    "setblock 1 -59 4 air",
    "setblock 1 -59 6 soul_sand",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, walls)])
}

fn walls(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, TOPS);
}
