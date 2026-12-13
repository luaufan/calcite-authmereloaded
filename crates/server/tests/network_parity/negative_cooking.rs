use std::net::SocketAddr;

use super::commands::{run, step_ticks};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "negative-cooking";
const COOLING_TICKS: u64 = 3;
const SETUP: &[&str] = &[
    "tick freeze",
    r#"setblock 2 -60 0 campfire[lit=false]{Items:[{Slot:0b,id:"minecraft:beef",count:1},{Slot:1b,id:"minecraft:cod",count:1}],CookingTimes:[I;40,1,0,0],CookingTotalTimes:[I;-5,600,0,0]}"#,
    r#"setblock 4 -60 0 furnace{Items:[{Slot:0b,id:"minecraft:beef",count:1}],cooking_time_spent:40,cooking_total_time:-5}"#,
    r#"setblock 6 -60 0 smoker{Items:[{Slot:0b,id:"minecraft:beef",count:1}],cooking_time_spent:1,cooking_total_time:100}"#,
];
const LOOKS: &[&str] = &["data get block 2 -60 0", "data get block 4 -60 0", "data get block 6 -60 0"];
const CLEANUP: &[&str] = &["setblock 2 -60 0 air", "setblock 4 -60 0 air", "setblock 6 -60 0 air", "kill @e[type=item]"];

fn cooling(session: &mut Session) {
    run(session, SETUP);
    step_ticks(session, COOLING_TICKS);
    run(session, LOOKS);
    run(session, CLEANUP);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, cooling)])
}
