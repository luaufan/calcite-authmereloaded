use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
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
];
const VILLAGER: &str = "summon villager 0.5 -60 0.5 {Age:-24000,UUID:[I;7,44,1,1],VillagerData:{type:\"minecraft:plains\",profession:\"minecraft:none\",level:1}}";
const SETTLE: Duration = Duration::from_millis(1500);
const PLAY_TICKS: u64 = 200;
const LOOK: &str = "data get entity 00000007-0000-002c-0000-000100000001 Pos";
const KILL: &[&str] = &["kill 00000007-0000-002c-0000-000100000001"];
const DYING_TICKS: u64 = 25;
const CLEANUP: &[&str] = &["fill 3 -60 0 4 -60 0 air", "tick unfreeze"];

fn playing(session: &mut Session) {
    run(session, SETUP);
    let summoned = synced_command(session, VILLAGER, SETTLE);
    for _ in 0..2 {
        step_ticks_in_phase(session, summoned, PLAY_TICKS);
        run(session, &[LOOK]);
    }
    run(session, KILL);
    step_ticks_in_phase(session, summoned, DYING_TICKS);
    run(session, CLEANUP);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, playing)])
}
