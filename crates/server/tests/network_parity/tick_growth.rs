use std::net::SocketAddr;

use super::commands::{run, step_ticks_on_sync};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "tick-growth";
const PHASE_TICKS: u64 = 100;
const SETTLE_SAVES: &str = "fill -16 -64 -16 47 -64 31 minecraft:stone replace minecraft:bedrock";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "gamerule spread_vines false",
    "weather clear",
    "time set midnight",
    "tp @s 12.5 -60 -2.5 0 0",
    "fill -48 -61 -48 63 -61 63 coarse_dirt replace grass_block",
    "fill 0 -60 4 4 -60 4 copper_block",
    "setblock 2 -59 4 exposed_cut_copper",
    "setblock 6 -60 4 weathered_copper",
    "setblock 10 -61 4 sand",
    "setblock 11 -61 4 water",
    "setblock 10 -60 4 sugar_cane",
    "setblock 14 -61 4 sand",
    "setblock 14 -60 4 cactus",
    "setblock 18 -60 4 bamboo_sapling",
    "fill 20 -60 4 20 -59 4 bamboo",
    "fill 0 -61 10 10 -61 10 farmland[moisture=7]",
    "setblock 5 -61 11 water",
    "setblock 1 -60 10 melon_stem[age=7]",
    "setblock 5 -60 10 pumpkin_stem[age=7]",
    "setblock 9 -60 10 melon_stem",
    "setblock 14 -59 10 stone",
    "setblock 14 -59 11 vine[north=true]",
    "setblock 15 -59 10 stone",
    "setblock 15 -58 11 vine[north=true]",
    "setblock 20 -59 10 budding_amethyst",
    "setblock 24 -60 10 closed_eyeblossom",
    "setblock 26 -60 10 open_eyeblossom",
    "fill 0 -61 16 4 -61 18 dirt",
    "setblock 2 -61 17 mycelium",
    "setblock 8 -60 16 brown_mushroom",
    "setblock 9 -60 18 red_mushroom",
    "fill 11 -57 15 13 -56 17 oak_leaves[distance=1]",
    "fill 12 -60 16 12 -56 16 oak_log",
    "fill 18 -57 15 20 -56 17 birch_leaves[distance=1,persistent=true]",
    "fill 19 -60 16 19 -56 16 birch_log",
];
const LOOKS: &[&str] = &[
    "fill 0 -60 4 6 -59 4 air replace copper_block",
    "fill 0 -60 4 6 -59 4 air replace exposed_copper",
    "fill 0 -60 4 6 -59 4 air replace weathered_cut_copper",
    "fill 10 -59 4 10 -50 4 air replace sugar_cane",
    "fill 14 -59 4 14 -50 4 air replace cactus",
    "fill 18 -60 4 20 -40 4 air replace bamboo",
    "fill 0 -60 9 10 -60 11 air replace melon",
    "fill 0 -60 9 10 -60 11 air replace pumpkin",
    "fill 0 -60 9 10 -60 11 air replace attached_melon_stem",
    "fill 12 -62 8 17 -55 13 air replace vine",
    "fill 19 -60 9 21 -58 11 air replace small_amethyst_bud",
    "fill 19 -60 9 21 -58 11 air replace medium_amethyst_bud",
    "fill 19 -60 9 21 -58 11 air replace large_amethyst_bud",
    "fill 19 -60 9 21 -58 11 air replace amethyst_cluster",
    "fill 24 -60 10 26 -60 10 air replace open_eyeblossom",
    "fill 0 -61 16 4 -61 18 stone replace mycelium",
    "fill 4 -61 12 14 -58 22 air replace brown_mushroom",
    "fill 4 -61 12 14 -58 22 air replace red_mushroom",
    "fill 11 -57 15 13 -56 17 air replace oak_leaves",
    "fill 18 -57 15 20 -56 17 air replace birch_leaves",
];
const FELLED: &[&str] = &["fill 12 -60 16 12 -56 16 air", "fill 19 -60 16 19 -56 16 air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, grow)])
}

fn grow(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &["tick freeze"]);
    run(session, FELLED);
    run(session, &["gamerule random_tick_speed 1024"]);
    step_ticks_on_sync(session, session.transcript.time_syncs + 1, PHASE_TICKS);
    run(session, &["gamerule spread_vines true"]);
    step_ticks_on_sync(session, session.transcript.time_syncs + 1, PHASE_TICKS);
    run(session, &["gamerule random_tick_speed 0"]);
    run(session, LOOKS);
    run(session, &["gamerule block_drops true", SETTLE_SAVES]);
}
