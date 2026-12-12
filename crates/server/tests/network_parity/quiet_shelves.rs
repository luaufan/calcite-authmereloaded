use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "quiet-shelves";
const QUIET: Duration = Duration::from_millis(2500);
const LEFT: [f32; 3] = [0.8, 0.5, 0.0];
const MIDDLE: [f32; 3] = [0.5, 0.5, 0.0];
const RIGHT: [f32; 3] = [0.2, 0.5, 0.0];
const EDGE: [f32; 3] = [0.5, 0.05, 0.0];
const SHELVES: [[i32; 3]; 3] = [[-1, -60, 3], [0, -60, 3], [1, -60, 3]];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear",
    "fill -1 -60 3 1 -60 3 oak_shelf[facing=north]",
    "setblock 0 -60 4 comparator[facing=north]",
    "setblock 1 -60 4 comparator[facing=south]",
    "setblock 4 -60 3 sculk_sensor",
];
const HOTBAR: &[&str] = &[
    "item replace entity @s hotbar.1 with dirt 5",
    "item replace entity @s hotbar.2 with stone 7",
    "item replace entity @s hotbar.4 with oak_log 2",
    r#"item replace entity @s hotbar.8 with stick[use_effects={interact_vibrations:false}]"#,
];
const POWER: &str = "fill -1 -61 3 1 -61 3 redstone_block";
const UNPOWER: &str = "fill -1 -61 3 1 -61 3 grass_block";
const LOOKS: &[&str] = &[
    "data get block -1 -60 3 Items",
    "data get block 0 -60 3 Items",
    "data get block 1 -60 3 Items",
    "data get entity @s Inventory",
];
const DONE: &[&str] = &["clear", "gamemode creative", "fill -1 -61 3 1 -61 3 grass_block", "fill -1 -60 3 4 -60 4 air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, shelve)])
}

fn hold(session: &mut Session, item: &str) {
    run(session, &[&format!("item replace entity @s weapon.mainhand with {item}")]);
}

fn shelve(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    let [west, middle, _] = SHELVES;
    let click = |shelf: [i32; 3], cursor: [f32; 3]| hand.click(MAIN_HAND, shelf, Direction::North, cursor);
    hold(session, "book 3");
    session.step("shelves three books", &[click(middle, LEFT)], QUIET);
    hold(session, r#"apple[use_effects={interact_vibrations:false}]"#);
    session.step("shelves a quiet apple", &[click(middle, MIDDLE)], QUIET);
    hold(session, "stick");
    session.step("swaps a stick for the quiet apple", &[click(middle, MIDDLE)], QUIET);
    session.step("swaps the quiet apple back for the stick", &[click(middle, MIDDLE)], QUIET);
    hold(session, "air");
    session.step("takes the books", &[click(middle, LEFT)], QUIET);
    session.step("reaches an empty slot", &[click(middle, RIGHT)], QUIET);
    hold(session, "emerald");
    session.step("shelves an emerald on the west shelf", &[click(west, RIGHT)], QUIET);
    session.step("clicks the shelf edge", &[click(west, EDGE)], QUIET);
    run(session, LOOKS);
    run(session, &[POWER]);
    run(session, HOTBAR);
    session.step("swaps the hotbar with the powered row", &[click(middle, MIDDLE)], QUIET);
    run(session, LOOKS);
    session.step("swaps it back", &[click(west, LEFT)], QUIET);
    run(session, LOOKS);
    run(session, &[UNPOWER]);
    session.step("swaps one slot on the unpowered row", &[click(middle, RIGHT)], QUIET);
    run(session, LOOKS);
    run(session, DONE);
}
