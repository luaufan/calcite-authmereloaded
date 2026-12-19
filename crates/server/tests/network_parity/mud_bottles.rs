use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::placement::{SETUP, hold};
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "mud-bottles";
const WATER: &str = r#"minecraft:potion[potion_contents={potion:"minecraft:water"}]"#;
const AWKWARD: &str = r#"minecraft:potion[potion_contents={potion:"minecraft:awkward"}]"#;
const WATER_LEAVING_A_STICK: &str = r#"minecraft:potion[potion_contents={potion:"minecraft:water"},use_remainder={id:"minecraft:stick"}]"#;
const BEDS: &[&str] = &[
    "setblock 1 -61 1 dirt",
    "setblock 2 -61 1 coarse_dirt",
    "setblock 1 -61 2 rooted_dirt",
    "setblock 2 -61 2 stone",
    "setblock -1 -61 1 dirt",
    "setblock -1 -61 2 grass_block",
    "setblock 1 -58 1 dirt",
];
const DISPENSERS: &[&str] = &[
    "setblock 3 -60 3 dirt",
    r#"setblock 3 -59 3 dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}}]}"#,
    "setblock 4 -60 3 stone",
    r#"setblock 4 -59 3 dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}}]}"#,
    "setblock -3 -60 3 dirt",
    r#"setblock -3 -59 3 dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:awkward"}}}]}"#,
];
const AWAY: &str = "tp @s 0.5 -60 -8.5 0 30";
const POWER: &[&str] = &["setblock 3 -58 3 redstone_block", "setblock 4 -58 3 redstone_block", "setblock -3 -58 3 redstone_block"];
const READ: &[&str] = &[
    "data get block 3 -59 3 Items",
    "data get block 4 -59 3 Items",
    "data get block -3 -59 3 Items",
    "data get entity @s Inventory",
];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const BOTTOM: [f32; 3] = [0.5, 0.0, 0.5];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, pour)])
}

fn pour_on(session: &mut Session, hand: &Sequence, item: &str, label: &str, pos: [i32; 3], face: Direction) {
    hold(session, item);
    let cursor = if face == Direction::Down { BOTTOM } else { TOP };
    session.step(label, &[hand.click(MAIN_HAND, pos, face, cursor)], STEP);
}

fn pour(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, SETUP);
    run(session, BEDS);
    run(session, &["gamemode survival"]);
    pour_on(session, &hand, WATER, "pours water on dirt", [1, -61, 1], Direction::Up);
    pour_on(session, &hand, AWKWARD, "pours an awkward potion on coarse dirt", [2, -61, 1], Direction::Up);
    pour_on(session, &hand, WATER, "pours water on stone", [2, -61, 2], Direction::Up);
    pour_on(session, &hand, WATER, "pours water on grass", [-1, -61, 2], Direction::Up);
    pour_on(session, &hand, WATER, "pours water on dirt's side", [-1, -61, 1], Direction::North);
    pour_on(session, &hand, WATER, "pours water up at dirt's underside", [1, -58, 1], Direction::Down);
    pour_on(session, &hand, WATER_LEAVING_A_STICK, "pours a bottle that leaves a stick on rooted dirt", [1, -61, 2], Direction::Up);
    run(session, &["data get entity @s Inventory", "gamemode creative"]);
    pour_on(session, &hand, WATER, "pours water on coarse dirt in creative", [2, -61, 1], Direction::Up);
    run(session, &["clear", "gamemode survival", AWAY]);
    run(session, DISPENSERS);
    run(session, POWER);
    session.step("waits for the dispensers", &[play::client_tick_end()], STEP);
    run(session, READ);
}
