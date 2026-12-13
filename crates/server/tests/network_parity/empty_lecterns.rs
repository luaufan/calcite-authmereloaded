use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::{run, step_ticks};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "empty-lecterns";
const LECTERN: [i32; 3] = [2, -60, 0];
const TOP: [f32; 3] = [0.5, 0.875, 0.5];
const PAGE_PULSE: u64 = 3;
const NEXT_PAGE: i32 = 2;
const THIRD_PAGE_JUMP: i32 = 102;

const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "tick freeze",
    r#"setblock 2 -60 0 lectern[facing=west,has_book=true]{Book:{id:"minecraft:writable_book",count:1},Page:3}"#,
    "setblock 1 -60 0 comparator[facing=west]",
    "setblock 2 -62 0 redstone_lamp",
    "clear",
    "item replace entity @s weapon.mainhand with stick",
];
const LOOKS: &[&str] = &["data get block 2 -60 0", "data get block 1 -60 0 OutputSignal"];

fn press(session: &mut Session, label: &str, id: i32) {
    let container = session.transcript.container;
    session.step(label, &[play::container_button_click(container, id)], STEP);
    step_ticks(session, PAGE_PULSE);
}

fn turning(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, LOOKS);
    let hand = Sequence::default();
    session.step("opens a lectern holding an empty book", &[hand.click(MAIN_HAND, LECTERN, Direction::Up, TOP)], STEP);
    press(session, "turns to the next page of an empty book", NEXT_PAGE);
    press(session, "jumps to the third page of an empty book", THIRD_PAGE_JUMP);
    run(session, LOOKS);
    run(session, &["setblock 2 -60 0 air", "setblock 1 -60 0 air"]);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, turning)])
}
