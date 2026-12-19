use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::{run, step_ticks};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "high-fire";
const TOP: [i32; 3] = [0, 319, 0];
const FACE: [f32; 3] = [0.5, 1.0, 0.5];
const DISPENSE_TICKS: u64 = 6;
const SETUP: &[&str] = &[
    "tick freeze",
    "gamemode survival",
    "attribute @s minecraft:gravity base set 0",
    "tp @s 0.5 320 1.5 180 60",
    "setblock 0 319 0 netherrack",
    r#"setblock 2 319 0 dispenser[facing=up]{Items:[{Slot:0b,id:"minecraft:flint_and_steel",count:1}]}"#,
    "clear",
    "item replace entity @s hotbar.0 with flint_and_steel",
    "item replace entity @s hotbar.1 with fire_charge 2",
];
const LOOKS: &[&str] = &["data get entity @s Inventory", "data get block 2 319 0 Items", "execute if block 0 320 0 fire", "execute if block 2 320 0 fire"];
const CLEANUP: &[&str] = &["fill 0 318 0 2 319 0 air", "gamemode creative"];

fn lighting(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    session.step("strikes flint and steel on top of the world", &[hand.click(MAIN_HAND, TOP, Direction::Up, FACE)], STEP);
    session.step("holds the fire charge", &[play::set_carried_item(1)], STEP);
    session.step("throws a fire charge on top of the world", &[hand.click(MAIN_HAND, TOP, Direction::Up, FACE)], STEP);
    run(session, &["setblock 2 318 0 redstone_block"]);
    step_ticks(session, DISPENSE_TICKS);
    run(session, LOOKS);
    run(session, CLEANUP);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, lighting)])
}
