use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "gameplay-overrides";
const SETTLE: Duration = Duration::from_millis(1500);
const BEGIN: &str = "function rules:begin";
const OVERRIDE_TICKS: u64 = 320;
const STRAW_FOOT: [i32; 3] = [2, -60, 0];
const TOP: [f32; 3] = [0.5, 0.5625, 0.5];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_monsters false",
    "gamerule mob_drops false",
    "difficulty easy",
    "time set 1000",
    "tp @s 0.5 -60 0.5 -90 0",
    "tick freeze",
    "setblock 2 -60 0 straw_bed[facing=east,part=foot]",
    "setblock 3 -60 0 straw_bed[facing=east,part=head]",
    "fill 19 -61 9 21 -58 11 glass hollow",
    "fill 25 -61 9 27 -58 11 glass hollow",
    "fill 47 -61 7 53 -61 13 oak_planks",
    "clear",
];
const LOOKS: &[&str] = &[
    "data get entity @s respawn",
    "execute unless entity @e[type=snow_golem]",
    "fill 8 -60 8 13 -60 13 air replace snow",
    "data get entity @e[type=piglin,limit=1] TimeInOverworld",
    "data get entity @e[type=hoglin,limit=1] TimeInOverworld",
    "execute if block 30 -59 10 creaking_heart[creaking_heart_state=awake]",
    "data get block 40 -60 10 bees",
    "execute unless entity @e[type=bee]",
    "fill 47 -61 7 53 -61 13 air replace oak_planks",
    "fill 47 -60 7 53 -60 13 air replace fire",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, overrides)])
}

fn overrides(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    session.step("uses the straw bed", &[Sequence::default().click(MAIN_HAND, STRAW_FOOT, Direction::Up, TOP)], STEP);
    let begun = synced_command(session, BEGIN, SETTLE);
    step_ticks_in_phase(session, begun, OVERRIDE_TICKS);
    run(session, LOOKS);
}
