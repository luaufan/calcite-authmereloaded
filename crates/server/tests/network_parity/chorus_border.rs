use std::net::SocketAddr;
use std::time::Duration;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "chorus-border";
const MEAL: Duration = Duration::from_millis(2500);
const UP: [f32; 2] = [0.0, -90.0];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamemode survival",
    "tp @s 0.5 -60 0.5 0 0",
    "worldborder center 0.5 0.5",
    "worldborder set 1",
    "clear",
    "item replace entity @s hotbar.0 with chorus_fruit 2",
];
const LOOKS: &[&str] = &["data get entity @s Pos", "worldborder set 59999968", "worldborder center 0 0", "gamemode creative"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, eat)])
}

fn eat(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    session.step("eats a chorus fruit inside a one-block border", &[hand.use_item(MAIN_HAND, UP)], MEAL);
    run(session, LOOKS);
}
