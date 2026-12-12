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

pub const GROUP: &str = "anvil-repairs";
const ANVIL: [i32; 3] = [-2, -60, 0];
const SIDE: [f32; 3] = [0.0, 0.5, 0.5];
const INVENTORY: i16 = 3;
const LEFT: i16 = 0;
const RIGHT: i16 = 1;
const RESULT: i16 = 2;
const SETUP: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 0.5 -90 0",
    "setblock -2 -60 0 anvil[facing=west]",
    "clear",
    "experience add @s 40 levels",
    r#"item replace entity @s inventory.0 with stick[max_stack_size=1,max_damage=100,damage=80,repairable={items:"minecraft:diamond"}]"#,
    "item replace entity @s inventory.1 with diamond 5",
    r##"item replace entity @s inventory.2 with iron_sword[damage=200,repairable={items:"#minecraft:planks"}]"##,
    "item replace entity @s inventory.3 with oak_planks 2",
    r#"item replace entity @s inventory.4 with iron_sword[damage=50,repairable={items:"minecraft:gold_ingot"}]"#,
    "item replace entity @s inventory.5 with iron_ingot 3",
    "item replace entity @s inventory.6 with iron_sword[damage=100]",
];
const PAIRS: [(i16, i16, bool); 4] = [(0, 1, true), (2, 3, true), (4, 5, false), (6, 5, true)];
const DONE: &[&str] = &["data get entity @s Inventory", "clear", "experience set @s 0 levels", "setblock -2 -60 0 air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, repairs)])
}

fn repairs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    session.step("opens the anvil", &[hand.click(MAIN_HAND, ANVIL, Direction::Up, SIDE)], STEP);
    for (item, material, repaired) in PAIRS {
        container_clicks(session, &[click("shifts the worn item in", INVENTORY + item, 0, ClickInput::QuickMove, &[], "")]);
        container_clicks(session, &[click("shifts the material in", INVENTORY + material, 0, ClickInput::QuickMove, &[], "")]);
        if repaired {
            container_clicks(session, &[click("takes the repaired item", RESULT, 0, ClickInput::QuickMove, &[], "")]);
            container_clicks(session, &[click("takes back the leftover material", RIGHT, 0, ClickInput::QuickMove, &[], "")]);
        } else {
            container_clicks(session, &[click("takes back the material", RIGHT, 0, ClickInput::QuickMove, &[], "")]);
            container_clicks(session, &[click("takes back the item", LEFT, 0, ClickInput::QuickMove, &[], "")]);
        }
    }
    let container = session.transcript.container;
    session.step("closes the anvil", &[play::container_close(container)], STEP);
    run(session, DONE);
}
