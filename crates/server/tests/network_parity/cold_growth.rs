use std::net::SocketAddr;

use super::commands::{run, step_ticks_on_sync};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "cold-growth";
const PHASE_STEPS: usize = 4;
const PHASE_TICKS: u64 = 100;
const SETTLE_SAVES: &str = "fill -16 -64 -16 63 -64 47 minecraft:stone replace minecraft:bedrock";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "gamerule max_snow_accumulation_height 3",
    "weather clear",
    "tp @s 24.5 -60 -4.5 0 0",
    "fillbiome 0 -64 16 47 -40 31 snowy_plains",
    "fill 32 -60 0 47 -60 15 cauldron",
    "fill 32 -60 16 47 -60 31 cauldron",
    "fill 1 -54 1 12 -54 3 stone",
    "fill 1 -55 1 12 -55 3 stone",
    "setblock 2 -54 2 water",
    "setblock 2 -56 2 pointed_dripstone[vertical_direction=down,thickness=tip]",
    "setblock 2 -60 2 cauldron",
    "setblock 5 -54 2 lava",
    "setblock 5 -56 2 pointed_dripstone[vertical_direction=down,thickness=tip]",
    "setblock 5 -60 2 cauldron",
    "setblock 8 -54 2 mud",
    "setblock 8 -56 2 pointed_dripstone[vertical_direction=down,thickness=tip]",
    "setblock 11 -54 2 water",
    "setblock 11 -55 2 dripstone_block",
    "setblock 11 -56 2 pointed_dripstone[vertical_direction=down,thickness=tip]",
    "setblock 11 -61 6 dripstone_block",
    "setblock 11 -60 6 pointed_dripstone[vertical_direction=up,thickness=tip]",
    "setblock 16 -61 2 end_stone",
    "setblock 16 -60 2 chorus_flower",
    "fill 10 -49 -4 22 -49 8 glass",
    "fill 19 -63 0 25 -56 6 glass",
    "fill 20 -63 1 24 -57 5 water",
    "setblock 22 -63 3 kelp",
    "setblock 26 -55 2 stone",
    "setblock 26 -56 2 cave_vines",
    "setblock 28 -55 2 netherrack",
    "setblock 28 -56 2 weeping_vines",
    "setblock 30 -60 2 twisting_vines",
    "tick freeze",
    "gamerule random_tick_speed 600",
];
const RAIN: &[&str] = &["gamerule random_tick_speed 10", "fill 0 -61 16 15 -61 31 water", "weather rain"];
const LOOKS: &[&str] = &[
    "gamerule random_tick_speed 0",
    "fill 0 -61 16 15 -61 31 water replace ice",
    "fill 16 -60 16 31 -60 31 air replace snow[layers=3]",
    "fill 16 -60 16 31 -60 31 air replace snow[layers=2]",
    "fill 16 -60 16 31 -60 31 air replace snow",
    "fill 32 -60 0 47 -60 15 cauldron replace water_cauldron",
    "fill 32 -60 16 47 -60 31 cauldron replace powder_snow_cauldron",
    "fill 32 -59 16 47 -59 31 air replace snow",
    "execute if block 2 -60 2 water_cauldron",
    "execute if block 5 -60 2 lava_cauldron",
    "execute if block 8 -54 2 clay",
    "fill 11 -60 2 11 -56 2 air replace pointed_dripstone",
    "fill 11 -60 6 11 -56 6 air replace pointed_dripstone",
    "fill 10 -61 -4 22 -50 8 air replace chorus_plant",
    "fill 10 -61 -4 22 -50 8 air replace chorus_flower",
    "fill 20 -63 1 24 -57 5 water replace kelp_plant",
    "fill 26 -60 2 26 -56 2 air replace cave_vines_plant",
    "fill 26 -60 2 26 -56 2 air replace cave_vines",
    "fill 28 -60 2 28 -56 2 air replace weeping_vines_plant",
    "fill 30 -60 2 30 -50 2 air replace twisting_vines_plant",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, weather)])
}

fn pass_time(session: &mut Session) {
    for _ in 0..PHASE_STEPS {
        step_ticks_on_sync(session, session.transcript.time_syncs + 1, PHASE_TICKS);
    }
}

fn weather(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    pass_time(session);
    run(session, RAIN);
    pass_time(session);
    run(session, LOOKS);
    run(session, &["weather clear", "gamerule block_drops true", SETTLE_SAVES]);
}
