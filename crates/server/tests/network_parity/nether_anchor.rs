use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::run;
use super::interaction::Sequence;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "nether-anchor";
const SETTLE: Duration = Duration::from_millis(1500);
const SIDE: f32 = 0.5;
const PERFORM_RESPAWN: i32 = 0;
const ANCHOR: [i32; 3] = [2, 128, 0];
const RULES: &[&str] = &["gamerule random_tick_speed 0", "gamerule keep_inventory true", "gamerule immediate_respawn false"];
const ARRIVE: &str = "execute in minecraft:the_nether run tp @s 2.5 128 -1.5 0 0";
const SETUP: &[&str] = &[
    "gamemode creative",
    "clear",
    "execute in minecraft:the_nether run setblock 2 128 0 respawn_anchor",
];
const LOOKS: &[&str] = &[
    "execute in minecraft:the_nether run data get block 2 128 0",
    "execute in minecraft:the_nether if block 2 128 0 respawn_anchor[charges=0]",
    "execute in minecraft:the_nether if block 2 128 0 respawn_anchor[charges=1]",
    "data get entity @s respawn",
    "data get entity @s Pos",
];
const BACK: &str = "execute in minecraft:the_nether run tp @s 2.5 128 -1.5 0 0";
const DONE: &[&str] = &["execute in minecraft:the_nether run setblock 2 128 0 air", "tp @s 0.5 -60 0.5 0 0", "clear"];
const TRIP: &str = "execute in minecraft:the_nether run tp @s 2.5 128 -1.5 0 0";
const HOME: &str = "execute in minecraft:overworld run tp @s 20.5 -60 0.5 0 0";

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, rest_at_anchor)])
}

fn rest_at_anchor(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    let operator = Sequence::default();
    run(session, RULES);
    session.step(&format!("/{ARRIVE}"), &[play::chat_command(ARRIVE)], SETTLE);
    run(session, SETUP);
    session.step("arrives in the Nether", &[play::client_tick_end()], SETTLE);
    run(session, &["item replace entity @s weapon.mainhand with glowstone"]);
    session.step("charges the anchor", &[operator.place_beside(ANCHOR, Direction::North, SIDE)], STEP);
    run(session, &["item replace entity @s weapon.mainhand with air"]);
    session.step("sets the spawn", &[operator.place_beside(ANCHOR, Direction::North, SIDE)], STEP);
    session.step("sets it again", &[operator.place_beside(ANCHOR, Direction::North, SIDE)], STEP);
    run(session, LOOKS);
    die_and_respawn(session, "respawns at the anchor");
    run(session, LOOKS);
    run(session, &[BACK]);
    session.step("back by the anchor", &[play::client_tick_end()], SETTLE);
    die_and_respawn(session, "respawns with the anchor empty");
    run(session, LOOKS);
    run(session, DONE);
    run(session, &[TRIP]);
    session.step("goes back to the Nether", &[play::client_tick_end()], SETTLE);
    run(session, &[HOME]);
    session.step("comes home 20 blocks away", &[play::client_tick_end()], SETTLE);
}

fn die_and_respawn(session: &mut Session, label: &str) {
    session.step("/kill @s", &[play::chat_command("kill @s")], SETTLE);
    session.defer_teleports();
    session.step(label, &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    session.confirm_teleport();
    session.transcript.confirm_teleports = true;
    session.step("loads in", &[play::client_tick_end()], SETTLE);
}
