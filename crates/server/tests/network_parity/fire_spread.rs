use std::net::SocketAddr;

use super::commands::{run, step_ticks_on_sync};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "fire-spread";
const BURN_STEPS: usize = 3;
const BURN_TICKS: u64 = 100;
const SETTLE_SAVES: &str = "fill -16 -64 -16 31 -64 31 minecraft:stone replace minecraft:bedrock";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "difficulty normal",
    "weather clear",
    "tp @s 3.5 -60 -6.5 0 0",
    "fill 0 -61 4 6 -61 10 oak_planks",
    "fill 0 -60 4 0 -57 4 oak_log",
    "fill 6 -60 4 6 -57 4 oak_log",
    "fill 0 -60 10 0 -57 10 oak_log",
    "fill 6 -60 10 6 -57 10 oak_log",
    "fill 1 -60 4 5 -58 4 bookshelf",
    "fill 1 -60 10 5 -58 10 white_wool",
    "fill 6 -60 5 6 -58 9 oak_leaves[persistent=true]",
    "fill 0 -60 5 0 -58 9 hay_block",
    "fill 0 -57 4 6 -57 10 spruce_planks",
    "fill 9 -61 4 11 -61 6 netherrack",
    "tick freeze",
    "setblock 10 -60 5 fire",
    "setblock 3 -60 7 fire",
];
const LOOKS: &[&str] = &[
    "fill -2 -62 2 12 -55 12 air replace fire",
    "fill -2 -62 2 12 -55 12 air replace oak_planks",
    "fill -2 -62 2 12 -55 12 air replace spruce_planks",
    "fill -2 -62 2 12 -55 12 air replace oak_log",
    "fill -2 -62 2 12 -55 12 air replace bookshelf",
    "fill -2 -62 2 12 -55 12 air replace white_wool",
    "fill -2 -62 2 12 -55 12 air replace oak_leaves",
    "fill -2 -62 2 12 -55 12 air replace hay_block",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, burn)])
}

fn burn_for_a_while(session: &mut Session) {
    for _ in 0..BURN_STEPS {
        step_ticks_on_sync(session, session.transcript.time_syncs + 1, BURN_TICKS);
    }
}

fn burn(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    burn_for_a_while(session);
    run(session, &["weather rain"]);
    burn_for_a_while(session);
    run(session, LOOKS);
    run(session, &["weather clear", "gamerule block_drops true", SETTLE_SAVES]);
}
