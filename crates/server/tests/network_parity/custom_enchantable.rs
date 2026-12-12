use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput};

use super::containers::{click, close, command};
use super::interaction::{MAIN_HAND, Sequence};
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use ClickInput::QuickMove;

pub const GROUP: &str = "custom-enchantable";
pub const SCHOLAR: &str = "Scholar";
pub const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "setworldspawn 0 -60 60",
];
const TABLE: [i32; 3] = [14, -60, 8];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const FIRST_OFFER: i32 = 0;
const GIFTS: &[&str] = &[
    "fill 12 -60 6 16 -59 6 bookshelf",
    "fill 12 -60 7 12 -59 9 bookshelf",
    "setblock 14 -60 8 enchanting_table",
    "item replace entity Scholar container.10 with iron_sword[enchantable={value:50}]",
    "item replace entity Scholar container.11 with stick[enchantable={value:10}]",
    "item replace entity Scholar container.12 with golden_shovel[!enchantable]",
    "item replace entity Scholar container.13 with diamond_pickaxe[enchantable={value:1}]",
    "item replace entity Scholar container.14 with book[enchantable={value:40}]",
];
const TRIES: &[(&str, i16)] = &[
    ("shifts in the very enchantable sword", 3),
    ("shifts in the enchantable stick", 4),
    ("shifts in the shovel that can't be enchanted", 5),
    ("shifts in the pickaxe with the lowest enchantability", 6),
    ("shifts in the highly enchantable book", 7),
];
const OUT_OF_TABLE: i16 = 0;
const LAST_HOTBAR: i16 = 37;

fn button(party: &mut Party, label: &str, id: i32) {
    let container = party.session(SCHOLAR).transcript.container;
    party.step(SCHOLAR, label, &[play::container_button_click(container, id)]);
}

fn enchanting(party: &mut Party) {
    party.join(SCHOLAR);
    party.join(OPERATOR);
    for line in GIFTS {
        command(party, OPERATOR, line);
    }
    party.leave(OPERATOR);
    let hand = Sequence::default();
    party.step(SCHOLAR, "opens a table among 15 bookshelves", &[hand.click(MAIN_HAND, TABLE, Direction::Up, TOP)]);
    for &(label, slot) in TRIES {
        click(party, SCHOLAR, label, slot, 0, QuickMove);
        click(party, SCHOLAR, "shifts it back out", OUT_OF_TABLE, 0, QuickMove);
    }
    click(party, SCHOLAR, "shifts the sword back in", LAST_HOTBAR, 0, QuickMove);
    button(party, "enchants the sword with the first offer", FIRST_OFFER);
    click(party, SCHOLAR, "shifts the enchanted sword out", OUT_OF_TABLE, 0, QuickMove);
    close(party, SCHOLAR, "closes the table");
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, enchanting)
}
