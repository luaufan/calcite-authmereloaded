use std::net::SocketAddr;

use calcite_protocol::play::{self, MovePlayer, PlayerAction};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "elytra-check";
const ANY_ENTITY: i32 = 0;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode survival",
    "item replace entity @s armor.chest with minecraft:elytra[minecraft:unbreakable={}]",
];
const RISEN: [f64; 3] = [0.5, -52.0, 0.5];
const FIRST_LEAP: [f64; 3] = [20.5, -53.0, 0.5];
const SECOND_LEAP: [f64; 3] = [40.5, -54.0, 0.5];
const LOOKS: &[&str] = &["data get entity @s Pos"];
const CHECK_OFF: &[&str] = &["gamerule elytra_movement_check false"];
const DONE: &[&str] = &[
    "gamerule elytra_movement_check true",
    "gamemode creative",
    "item replace entity @s armor.chest with air",
    "tp @s 0.5 -60 0.5 0 0",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, leap_gliding)])
}

fn at(position: [f64; 3]) -> [Vec<u8>; 2] {
    let movement = MovePlayer { position: Some(position), rotation: None, on_ground: false, horizontal_collision: false };
    [play::move_player(&movement), play::client_tick_end()]
}

fn leap_gliding(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    session.step("jumps up", &at(RISEN), STEP);
    session.step("spreads its wings", &[play::player_command(ANY_ENTITY, PlayerAction::StartFallFlying)], STEP);
    session.step("leaps with the check on", &at(FIRST_LEAP), STEP);
    run(session, LOOKS);
    run(session, CHECK_OFF);
    session.step("leaps with the check off", &at(FIRST_LEAP), STEP);
    session.step("leaps again", &at(SECOND_LEAP), STEP);
    run(session, LOOKS);
    run(session, DONE);
}
