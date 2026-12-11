use std::net::SocketAddr;

use super::commands::{run, step_ticks_on_sync};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "icicle-melt";
const MELTING_TICKS: u64 = 100;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "fill -96 -61 -96 111 -61 7 coarse_dirt replace grass_block",
    "fill -96 -61 8 111 -61 111 coarse_dirt replace grass_block",
    "fill 18 -55 -2 42 -55 8 stone",
    "setblock 20 -56 0 icicle[attached=true,vertical_direction=down,thickness=frustum]",
    "setblock 20 -57 0 icicle[vertical_direction=down,thickness=tip]",
    "setblock 23 -56 0 icicle[attached=true,vertical_direction=down,thickness=base]",
    "setblock 23 -57 0 icicle[vertical_direction=down,thickness=frustum]",
    "setblock 23 -58 0 icicle[vertical_direction=down,thickness=tip]",
    "setblock 20 -60 4 icicle[attached=true,vertical_direction=up,thickness=frustum]",
    "setblock 20 -59 4 icicle[vertical_direction=up,thickness=tip]",
    "setblock 21 -60 2 torch",
    "setblock 40 -56 0 icicle[attached=true,vertical_direction=down,thickness=frustum]",
    "setblock 40 -57 0 icicle[vertical_direction=down,thickness=tip]",
    "setblock 40 -61 6 magma_block",
    "setblock 40 -60 6 icicle[attached=true,vertical_direction=up,thickness=frustum]",
    "setblock 40 -59 6 icicle[vertical_direction=up,thickness=tip]",
    "tp @s 30.5 -60 -6.5 0 0",
];
const LOOKS: &[&str] = &[
    "execute if block 20 -57 0 icicle",
    "execute if block 23 -57 0 icicle",
    "execute if block 20 -59 4 icicle",
    "execute if block 40 -57 0 icicle",
    "execute if block 40 -59 6 icicle",
    "execute if entity @e[type=falling_block]",
    "execute if entity @e[type=item]",
];
const SETTLE_SAVES: &str = "fill -16 -64 -16 47 -64 31 minecraft:stone replace minecraft:bedrock";

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, melt)])
}

fn melt(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &["tick freeze", "gamerule random_tick_speed 4096"]);
    step_ticks_on_sync(session, session.transcript.time_syncs + 1, MELTING_TICKS);
    run(session, &["gamerule random_tick_speed 0"]);
    run(session, LOOKS);
    run(session, &[SETTLE_SAVES]);
}
