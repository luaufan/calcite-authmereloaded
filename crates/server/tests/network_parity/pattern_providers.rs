use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput};

use super::clicks::{Click, click, container_clicks};
use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;
use ClickInput::{Pickup, QuickMove};

pub const GROUP: &str = "pattern-providers";
const LOOM: [i32; 3] = [-2, -60, 2];
const SMITHING_TABLE: [i32; 3] = [2, -60, -2];
const SIDE: [f32; 3] = [0.0, 0.5, 0.5];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "setblock -2 -60 2 loom",
    "setblock 2 -60 -2 smithing_table",
    "clear",
    "item replace entity @s inventory.0 with white_banner",
    "item replace entity @s inventory.1 with red_dye[!dye]",
    "item replace entity @s inventory.2 with blue_dye 2",
    "item replace entity @s inventory.3 with creeper_banner_pattern[provides_banner_patterns=[globe,skull,flow]]",
    "item replace entity @s inventory.4 with flower_banner_pattern[!provides_banner_patterns]",
    "item replace entity @s inventory.5 with paper[provides_banner_patterns=globe]",
    "item replace entity @s inventory.6 with coast_armor_trim_smithing_template 3",
    "item replace entity @s inventory.7 with iron_chestplate",
    "item replace entity @s inventory.8 with iron_ingot[provides_trim_material=diamond]",
    "item replace entity @s inventory.9 with gold_ingot[!provides_trim_material]",
    "item replace entity @s inventory.10 with iron_chestplate[trim={material:diamond,pattern:coast}]",
];

const WEAVING: &[Click] = &[
    click("shifts the banner in", 4, 0, QuickMove, &[], ""),
    click("shifts in red dye that isn't a dye", 5, 0, QuickMove, &[], ""),
    click("shifts blue dye in", 6, 0, QuickMove, &[], ""),
    click("shifts in a pattern that provides three", 7, 0, QuickMove, &[], ""),
];

const REWEAVING: &[Click] = &[
    click("shifts the three-pattern item out", 2, 0, QuickMove, &[], ""),
    click("shifts in a pattern that provides none", 8, 0, QuickMove, &[], ""),
    click("shifts in paper that provides the globe", 9, 0, QuickMove, &[], ""),
];

const TAKING: &[Click] = &[
    click("takes the banner", 3, 0, Pickup, &[], ""),
    click("puts it away", 30, 0, Pickup, &[], ""),
];

const SMITHING: &[Click] = &[
    click("shifts the trim template in", 10, 0, QuickMove, &[], ""),
    click("shifts the chestplate in", 11, 0, QuickMove, &[], ""),
    click("shifts in iron that provides diamond", 12, 0, QuickMove, &[], ""),
    click("shifts the iron out", 2, 0, QuickMove, &[], ""),
    click("shifts in gold that provides nothing", 13, 0, QuickMove, &[], ""),
    click("shifts the chestplate out", 1, 0, QuickMove, &[], ""),
    click("shifts in a chestplate already trimmed with diamond", 14, 0, QuickMove, &[], ""),
];

fn open(session: &mut Session, hand: &Sequence, label: &str, pos: [i32; 3]) {
    session.step(label, &[hand.click(MAIN_HAND, pos, Direction::Up, SIDE)], STEP);
}

fn close(session: &mut Session, label: &str) {
    let container = session.transcript.container;
    session.step(label, &[play::container_close(container)], STEP);
}

fn button(session: &mut Session, label: &str, id: i32) {
    let container = session.transcript.container;
    session.step(label, &[play::container_button_click(container, id)], STEP);
}

fn workshop(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    open(session, &hand, "opens the loom", LOOM);
    container_clicks(session, WEAVING);
    button(session, "picks the third provided pattern", 2);
    button(session, "picks a pattern past the provided ones", 3);
    container_clicks(session, REWEAVING);
    container_clicks(session, TAKING);
    close(session, "closes the loom");
    open(session, &hand, "opens the smithing table", SMITHING_TABLE);
    container_clicks(session, SMITHING);
    close(session, "closes the smithing table");
    run(session, &["data get entity @s Inventory"]);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, workshop)])
}
