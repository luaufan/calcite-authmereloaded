use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "turtle-helmet";
const SETTLE: Duration = Duration::from_millis(1500);
const PLAN_TICKS: u64 = 20;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "fill 2 -60 2 4 -56 4 glass",
    "fill 3 -60 3 3 -57 3 air",
    "tp @s 0.5 -60 0.5 0 0",
    "effect clear @s",
    "tick freeze",
];
const READ: &[&str] = &[
    "data get entity @s active_effects[0].id",
    "data get entity @s active_effects[0].amplifier",
    "data get entity @s active_effects[0].show_icon",
    "data get entity @s active_effects[0].show_particles",
    "effect clear @s",
];
const DONE: &[&str] = &["tick unfreeze", "fill 2 -60 2 4 -56 4 air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, wear_helmet)])
}

fn wear_helmet(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for plan in ["slots", "dive"] {
        let command = format!("function turtle:{plan}");
        session.step(&format!("/{command}"), &[play::chat_command(&command)], SETTLE);
        step_ticks_at_once(session, PLAN_TICKS);
        run(session, READ);
    }
    run(session, DONE);
}
