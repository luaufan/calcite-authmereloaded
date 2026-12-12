use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;

use super::farm::{alone, commands, freeze};
use super::interaction::{MAIN_HAND, Sequence, select};
use super::mobs::use_on;
use super::party::{Party, compare_parties};
use super::players::{OPERATOR, uuid_array};

pub const GROUP: &str = "dye-components";
const SETTLE: Duration = Duration::from_millis(1500);
const BLUE_RED_DYE: i16 = 0;
const PLAIN_BLUE_DYE: i16 = 1;
const GREEN_STICK: i16 = 2;
const SIGN: [i32; 3] = [0, -60, -2];
const SIGN_FACE: [f32; 3] = [0.5, 0.5, 0.5];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 180 0",
    "clear",
    "item replace entity @s hotbar.0 with red_dye[dye=blue] 8",
    "item replace entity @s hotbar.1 with blue_dye[!dye] 8",
    "item replace entity @s hotbar.2 with stick[dye=green] 8",
    r#"setblock 0 -60 -2 oak_sign[rotation=0]{front_text:{messages:["\"Hi\"","\"\"","\"\"","\"\""]}}"#,
];
const LOOKS: &[&str] = &[
    "data get entity @e[type=sheep,limit=1] Color",
    "data get entity @e[type=wolf,limit=1] CollarColor",
    "data get entity @e[type=wolf,limit=1] Sitting",
    "data get entity @e[type=cat,limit=1] CollarColor",
    "data get entity @e[type=cat,limit=1] Sitting",
    "data get block 0 -60 -2 front_text",
    "data get entity @s Inventory",
];

fn animals() -> Vec<String> {
    let owner = uuid_array(OPERATOR);
    vec![
        "summon sheep 2.5 -60 0.5 {NoAI:1b,UUID:[I;9,9,8,1]}".to_owned(),
        format!("summon wolf -1.5 -60 0.5 {{NoAI:1b,UUID:[I;9,9,8,2],Owner:{owner},CollarColor:14b}}"),
        format!("summon cat 0.5 -60 2.5 {{NoAI:1b,UUID:[I;9,9,8,3],Owner:{owner},CollarColor:14b}}"),
    ]
}

fn dyeing(party: &mut Party<'_>) {
    alone(party);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    commands(party, SETUP, SETTLE);
    freeze(party);
    let animals = animals();
    let animals: Vec<&str> = animals.iter().map(String::as_str).collect();
    let mobs = commands(party, &animals, SETTLE);
    let [sheep, wolf, cat] = [mobs[0], mobs[1], mobs[2]];
    let tries: [(&str, i16, i32); 9] = [
        ("uses blue-dyeing red dye on the sheep", BLUE_RED_DYE, sheep),
        ("uses dyeless blue dye on the sheep", PLAIN_BLUE_DYE, sheep),
        ("uses a green-dyeing stick on the sheep", GREEN_STICK, sheep),
        ("uses blue-dyeing red dye on the wolf", BLUE_RED_DYE, wolf),
        ("uses dyeless blue dye on the wolf", PLAIN_BLUE_DYE, wolf),
        ("uses a green-dyeing stick on the wolf", GREEN_STICK, wolf),
        ("uses blue-dyeing red dye on the cat", BLUE_RED_DYE, cat),
        ("uses dyeless blue dye on the cat", PLAIN_BLUE_DYE, cat),
        ("uses a green-dyeing stick on the cat", GREEN_STICK, cat),
    ];
    for (label, slot, target) in tries {
        party.step_for(OPERATOR, label, &[select(slot), use_on(target)], SETTLE);
    }
    let hand = Sequence::default();
    party.step_for(OPERATOR, "uses dyeless blue dye on the sign", &[select(PLAIN_BLUE_DYE), hand.click(MAIN_HAND, SIGN, Direction::South, SIGN_FACE)], SETTLE);
    party.step_for(OPERATOR, "uses blue-dyeing red dye on the sign", &[select(BLUE_RED_DYE), hand.click(MAIN_HAND, SIGN, Direction::South, SIGN_FACE)], SETTLE);
    commands(party, LOOKS, SETTLE);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, dyeing)
}
