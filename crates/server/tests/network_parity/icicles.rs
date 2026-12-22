use std::net::SocketAddr;

use calcite_data::Direction;

use super::commands::{run, step_ticks_at_once};
use super::interaction::Sequence;
use super::join::Session;
use super::placement::{CLEAR, DOWN, KILL_DROPS, LEVEL, RESTORE, SETUP, SOUTH, ground, look, place, place_beside};
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "icicles";

const UP: f32 = -60.0;
const FREEZE: &[&str] = &["tick freeze"];
const FALL_TICKS: u64 = 60;
const BREAK_TICKS: u64 = 120;
const UNSUPPORT: &[&str] = &["setblock 2 -57 4 air"];
const CEILING: &[&str] = &["fill -3 -57 1 3 -57 4 stone"];
const PIGS: &[&str] = &[
    r#"summon pig 2.5 -60 4.5 {NoAI:1b,Silent:1b,Tags:["under"]}"#,
    r#"summon pig -0.5 -54 5.5 {NoAI:1b,Silent:1b,Tags:["faller"]}"#,
];
const CHECKS: &[&str] = &[
    "data get entity @e[tag=under,limit=1] Health",
    "data get entity @e[tag=faller,limit=1] Health",
    "kill @e[type=pig]",
];
const TRIDENT: &[&str] = &["summon trident -3.5 -59.5 2.5 {Motion:[1.0d,0.0d,0.0d],NoGravity:1b}"];
const CLEANUP: &[&str] = &["kill @e[type=trident]", "kill @e[type=falling_block]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hang)])
}

fn hang(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, SETUP);
    run(session, CEILING);
    look(session, SOUTH, UP);
    place_beside(session, &hand, "icicle", [-2, -57, 2], Direction::Down);
    place_beside(session, &hand, "icicle", [-2, -58, 2], Direction::Down);
    place_beside(session, &hand, "icicle", [2, -57, 4], Direction::Down);
    place_beside(session, &hand, "icicle", [2, -58, 4], Direction::Down);
    look(session, SOUTH, DOWN);
    place(session, &hand, "icicle", ground(-1, 2));
    place(session, &hand, "icicle", [-1, -60, 2]);
    look(session, SOUTH, LEVEL);
    place(session, &hand, "icicle", ground(-1, 5));
    run(session, FREEZE);
    run(session, PIGS);
    step_ticks_at_once(session, FALL_TICKS);
    run(session, UNSUPPORT);
    step_ticks_at_once(session, FALL_TICKS);
    run(session, CHECKS);
    run(session, TRIDENT);
    step_ticks_at_once(session, BREAK_TICKS);
    run(session, CLEANUP);
    run(session, &[CLEAR, KILL_DROPS, RESTORE]);
}
