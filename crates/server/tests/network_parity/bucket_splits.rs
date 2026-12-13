use std::net::SocketAddr;

use super::commands::{run, step_ticks};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "bucket-splits";
const DEATH_TICKS: u64 = 25;
const SETUP: &[&str] = &[
    "tick freeze",
    r#"summon sulfur_cube 2.5 -60 0.5 {NoAI:1b,Silent:1b,Size:1,from_bucket:1b,UUID:[I;7,21,1,1]}"#,
    r#"summon sulfur_cube 6.5 -60 0.5 {NoAI:1b,Silent:1b,Size:1,UUID:[I;7,21,1,2]}"#,
    "kill @e[type=sulfur_cube]",
];
const LOOKS: &[&str] = &[
    "execute if entity @e[type=sulfur_cube,nbt={from_bucket:1b}]",
    "execute if entity @e[type=sulfur_cube,nbt={from_bucket:0b}]",
    "kill @e[type=sulfur_cube]",
    "kill @e[type=item]",
    "kill @e[type=experience_orb]",
];

fn splitting(session: &mut Session) {
    run(session, SETUP);
    step_ticks(session, DEATH_TICKS);
    run(session, LOOKS);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, splitting)])
}
