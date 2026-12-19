use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "hooked";

const STAND: [f64; 3] = [0.5, -60.0, 0.5];
const SETTLE: Duration = Duration::from_millis(1500);
const FLIGHT_TICKS: u64 = 20;
const PULL_TICKS: u64 = 20;
const AT_PIG: [f32; 2] = [-90.0, 15.0];
const SCENE: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 1 -61 -6 24 -61 6 stone",
    "item replace entity @s weapon.mainhand with fishing_rod",
    "tick freeze",
];
const PIG: &str = r#"summon pig 3.5 -60 0.5 {Silent:1b,Tags:["hooked"]}"#;
const LOOKS: &[&str] = &[
    "data get entity @e[tag=hooked,limit=1] Pos",
    "data get entity @e[tag=hooked,limit=1] Motion",
    "data get entity @s SelectedItem",
];
const KILL: &[&str] = &["kill @e[tag=hooked]"];
const DYING_TICKS: u64 = 25;
const CLEANUP: &[&str] = &["kill @e[type=item]", "clear @s", "tick unfreeze"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hook)])
}

fn hook(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in SCENE {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
    let summoned = synced_command(session, PIG, SETTLE);
    let stand = MovePlayer { position: Some(STAND), rotation: None, on_ground: true, horizontal_collision: false };
    session.step("stands still", &[play::move_player(&stand), play::client_tick_end()], SETTLE);
    let hand = Sequence::default();
    session.step("casts at the pig", &[hand.use_item(MAIN_HAND, AT_PIG)], SETTLE);
    step_ticks_in_phase(session, summoned, FLIGHT_TICKS);
    session.step("reels the hooked pig in", &[hand.use_item(MAIN_HAND, AT_PIG)], SETTLE);
    step_ticks_in_phase(session, summoned, PULL_TICKS);
    run(session, LOOKS);
    run(session, KILL);
    step_ticks_in_phase(session, summoned, DYING_TICKS);
    run(session, CLEANUP);
}
