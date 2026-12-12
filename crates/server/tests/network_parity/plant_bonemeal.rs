use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "plant-bonemeal";
const PULSES: usize = 8;
const DISPENSE_DELAY: &str = "tick step 6";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 20.5 -60 4.5 0 0",
    "fill 0 -62 8 6 -58 14 glass",
    "fill 1 -61 9 5 -61 13 brain_coral_block",
    "fill 1 -60 9 5 -59 13 water",
    "setblock 3 -60 11 sea_pickle[waterlogged=true]",
    "fill 8 -62 8 14 -58 14 glass",
    "fill 9 -61 9 13 -61 13 sand",
    "fill 9 -60 9 13 -59 13 water",
    "setblock 11 -60 11 seagrass",
    "setblock 11 -60 9 kelp",
    "fill 3 -60 19 7 -58 19 stone",
    "setblock 4 -60 20 glow_lichen[north=true]",
    "setblock 8 -60 20 pink_petals",
    "setblock 12 -60 20 wildflowers",
    "setblock 16 -61 20 moss_block",
    "setblock 16 -60 20 small_dripleaf[half=lower]",
    "setblock 16 -59 20 small_dripleaf[half=upper]",
    "setblock 20 -61 20 moss_block",
    "setblock 20 -60 20 big_dripleaf",
    "setblock 24 -57 20 netherrack",
    "setblock 24 -58 20 weeping_vines",
    "setblock 28 -60 20 twisting_vines",
    "setblock 32 -57 20 stone",
    "setblock 32 -58 20 cave_vines",
    "setblock 36 -61 20 farmland[moisture=7]",
    "setblock 36 -60 20 pitcher_crop",
    "setblock 40 -60 20 short_grass",
    "setblock 44 -60 20 fern",
    "tick freeze",
];
const TARGETS: [[i32; 3]; 15] = [
    [3, -60, 11],
    [11, -60, 11],
    [11, -60, 9],
    [4, -60, 20],
    [8, -60, 20],
    [12, -60, 20],
    [16, -60, 20],
    [20, -60, 20],
    [24, -58, 20],
    [28, -60, 20],
    [32, -58, 20],
    [36, -60, 20],
    [40, -60, 20],
    [44, -60, 20],
    [3, -60, 9],
];
const LOOKS: &[&str] = &[
    "fill 1 -60 9 5 -59 13 water replace sea_pickle",
    "fill 9 -60 9 13 -59 13 water replace tall_seagrass",
    "fill 9 -60 9 13 -59 13 water replace seagrass",
    "fill 9 -60 9 13 -59 13 water replace kelp_plant",
    "fill 0 -61 18 8 -57 22 air replace glow_lichen",
    "execute if block 8 -60 20 pink_petals[flower_amount=4]",
    "execute if block 12 -60 20 wildflowers[flower_amount=4]",
    "fill 16 -60 20 16 -50 20 air replace big_dripleaf_stem",
    "fill 20 -60 20 20 -50 20 air replace big_dripleaf_stem",
    "fill 24 -64 20 24 -58 20 air replace weeping_vines_plant",
    "fill 28 -60 20 28 -50 20 air replace twisting_vines_plant",
    "fill 32 -64 20 32 -58 20 air replace cave_vines_plant[berries=true]",
    "fill 32 -64 20 32 -58 20 air replace cave_vines[berries=true]",
    "execute if block 36 -59 20 pitcher_plant",
    "execute if block 40 -59 20 tall_grass",
    "execute if block 44 -59 20 large_fern",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, grow)])
}

fn dispenser([x, y, z]: [i32; 3]) -> String {
    format!(r#"setblock {} {y} {z} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:bone_meal",count:64}}]}}"#, x - 1)
}

fn powered(on: bool) -> Vec<String> {
    let block = if on { "redstone_block" } else { "air" };
    TARGETS.iter().map(|[x, y, z]| format!("setblock {} {y} {z} {block}", x - 2)).collect()
}

fn grow(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let dispensers: Vec<String> = TARGETS.iter().copied().map(dispenser).collect();
    run(session, &dispensers.iter().map(String::as_str).collect::<Vec<_>>());
    let on = powered(true);
    let off = powered(false);
    for _ in 0..PULSES {
        run(session, &on.iter().map(String::as_str).collect::<Vec<_>>());
        run(session, &[DISPENSE_DELAY]);
        run(session, &off.iter().map(String::as_str).collect::<Vec<_>>());
        run(session, &["tick step 1"]);
    }
    run(session, LOOKS);
}
