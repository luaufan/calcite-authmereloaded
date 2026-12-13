use std::net::SocketAddr;

use calcite_protocol::play::{self, ItemAction, MovePlayer};

use super::commands::{self as console, synced_command};
use super::dragons::{HALL, SETTLE, finish};
use super::interaction::single;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "dragon-jabs";
const MOUNT: &str = r#"summon ender_dragon 40.5 -50 0.5 {Silent:1b,UUID:[I;9,42,1,1],Rotation:[0f,0f],Tags:["mount"],attributes:[{id:"minecraft:scale",base:0.0625d}]}"#;
const SADDLE: &[&str] = &[
    "tick step 1",
    "data merge entity @e[tag=mount,limit=1] {NoAI:1b}",
    "item replace entity @s weapon.mainhand with iron_spear",
    "ride @s mount @e[tag=mount,limit=1]",
];
const LOOKS: [[f32; 2]; 3] = [[-90.0, 20.0], [90.0, 20.0], [-90.0, 35.0]];
const QUESTIONS: &[&str] = &["data get entity @e[tag=mount,limit=1] Health", "data get entity @s Pos", "ride @s dismount", "tp @s 20.5 -60 0.5 -90 0"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, jabs)])
}

fn look(rotation: [f32; 2]) -> Vec<u8> {
    play::move_player(&MovePlayer { position: None, rotation: Some(rotation), on_ground: false, horizontal_collision: false })
}

fn jabs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    synced_command(session, MOUNT, SETTLE);
    console::run(session, SADDLE);
    for rotation in LOOKS {
        session.step(&format!("jabs its own mount looking {rotation:?}"), &[look(rotation), single(ItemAction::Stab)], SETTLE);
    }
    console::run(session, QUESTIONS);
    finish(session);
}
