use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::{self, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "puffer-stings";
const SETTLE: Duration = Duration::from_millis(1500);
const PERFORM_RESPAWN: i32 = 0;
const DYING_TICKS: u64 = 25;

const ARENA: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "forceload add 0 192 31 223",
    "gamemode creative",
    "tp @s 8.5 -60 196.5 0 0",
    "tick freeze",
    "damage @s 18 minecraft:out_of_world",
];
const PUFFER: &str = "summon pufferfish 8.5 -60 201.0 {NoAI:1b,PuffState:2,Rotation:[0f,0f],UUID:[I;7,7,15,1]}";
const EXPOSED: &str = "gamemode survival";
const BESIDE: &str = "tp @s 8.5 -60 200.5 0 0";
const RECOVER: &[&str] = &["gamemode creative", "kill @e[type=pufferfish]"];
const ARENA_GONE: &[&str] = &["tick unfreeze", "forceload remove 0 192 31 223"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, stung)])
}

fn stung(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    commands::run(session, ARENA);
    let summoned = synced_command(session, PUFFER, SETTLE);
    session.step("leaves creative away from the puffed fish", &[play::chat_command(EXPOSED)], SETTLE);
    session.step("steps beside the puffed fish", &[play::chat_command(BESIDE)], SETTLE);
    session.step("respawns after the sting", &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    commands::run(session, RECOVER);
    step_ticks_in_phase(session, summoned, DYING_TICKS);
    commands::run(session, ARENA_GONE);
}
