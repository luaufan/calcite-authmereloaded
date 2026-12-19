use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "ice-balls";

const STAND: [f64; 3] = [0.5, -60.0, 0.5];
const SETTLE: Duration = Duration::from_millis(1500);
const FLIGHT: Duration = Duration::from_millis(2500);
const EAST: [f32; 2] = [-90.0, 0.0];
const AT_PIG: [f32; 2] = [-90.0, 12.0];
const SCENE: &[&str] = &[
    "gamerule mob_drops false",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 1 -61 -8 24 -61 8 stone",
    "fill 10 -60 -4 10 -56 4 stone",
    r#"summon pig 5.5 -60 0.5 {NoAI:1b,Silent:1b,Tags:["target"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    "item replace entity @s weapon.mainhand with ice_ball 16",
];
const HURT: &[&str] = &["data get entity @e[tag=target,limit=1] Health", "kill @e[tag=target]", "data get entity @s SelectedItem"];
const BLAZE: &[&str] = &[
    r#"summon blaze 5.5 -60 0.5 {NoAI:1b,Silent:1b,Tags:["blaze"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    r#"summon ice_ball 2.5 -59.2 0.5 {Motion:[1.0d,0.0d,0.0d],NoGravity:1b}"#,
];
const BLAZE_HURT: &[&str] = &["data get entity @e[tag=blaze,limit=1] Health", "kill @e[tag=blaze]"];
const DISPENSER: &[&str] = &[
    "setblock 4 -60 -6 dispenser[facing=east]{Items:[{Slot:0b,id:\"minecraft:ice_ball\",count:2}]}",
    "setblock 4 -59 -6 redstone_block",
];
const CLEANUP: &[&str] = &[
    "setblock 4 -59 -6 air",
    "setblock 4 -60 -6 air",
    "kill @e[type=ice_ball]",
    "kill @e[type=item]",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, throw_ice)])
}

fn throw_ice(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    commands(session, SCENE);
    let stand = MovePlayer { position: Some(STAND), rotation: None, on_ground: true, horizontal_collision: false };
    session.step("stands still", &[play::move_player(&stand), play::client_tick_end()], SETTLE);
    let hand = Sequence::default();
    session.step("throws an ice ball at the pig", &[hand.use_item(MAIN_HAND, AT_PIG)], FLIGHT);
    commands(session, HURT);
    session.step("throws an ice ball at the wall", &[hand.use_item(MAIN_HAND, EAST)], FLIGHT);
    for command in BLAZE {
        session.step(&format!("/{command}"), &[play::chat_command(command)], FLIGHT);
    }
    commands(session, BLAZE_HURT);
    for command in DISPENSER {
        session.step(&format!("/{command}"), &[play::chat_command(command)], FLIGHT);
    }
    commands(session, CLEANUP);
}

fn commands(session: &mut Session, commands: &[&str]) {
    for command in commands {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
}
