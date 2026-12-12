use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput};

use super::clicks::{click, container_clicks};
use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "anvil-wear";
const ANVIL: [i32; 3] = [-2, -60, 0];
const SIDE: [f32; 3] = [0.0, 0.5, 0.5];
const STICKS: i16 = 10;
const FIRST_STICK_SLOT: i16 = 3;
const SETUP: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 0.5 -90 0",
    "setblock -2 -60 0 anvil[facing=west]",
    "clear",
    "experience add @s 40 levels",
];
const DONE: &[&str] = &["clear", "experience set @s 0 levels", "setblock -2 -60 0 air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, wear)])
}

fn wear(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let sticks: Vec<String> = (0..STICKS).map(|slot| format!("item replace entity @s inventory.{slot} with stick")).collect();
    run(session, &sticks.iter().map(String::as_str).collect::<Vec<_>>());
    let hand = Sequence::default();
    session.step("opens the anvil", &[hand.click(MAIN_HAND, ANVIL, Direction::Up, SIDE)], STEP);
    for slot in FIRST_STICK_SLOT..FIRST_STICK_SLOT + STICKS {
        container_clicks(session, &[click("shifts a stick in", slot, 0, ClickInput::QuickMove, &[], "")]);
        session.step("names it Wand", &[play::rename_item("Wand")], STEP);
        container_clicks(session, &[click("takes the wand, which wears the anvil by chance", 2, 0, ClickInput::QuickMove, &[], "")]);
    }
    let container = session.transcript.container;
    session.step("closes the anvil", &[play::container_close(container)], STEP);
    run(session, DONE);
}
