use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::commands;
use super::interaction::Sequence;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "aqua-digs";
const SETTLE: Duration = Duration::from_millis(1500);
const DRY: [f64; 3] = [0.5, -60.0, 0.5];
const WET: [f64; 3] = [1.5, -60.0, 0.5];
const FLOATING: [f64; 3] = [1.5, -59.8, 0.5];
const BESIDE_WET: [i32; 3] = [2, -60, 0];

const SCENE: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode survival",
    "effect give @s minecraft:water_breathing infinite 0 true",
    "attribute @s minecraft:block_break_speed base set 20",
    r#"item replace entity @s armor.head with diamond_helmet[enchantments={"minecraft:aqua_affinity":1}]"#,
    "tick freeze",
    "setblock 1 -59 0 water",
    "setblock 2 -60 0 dirt",
];
const DUG: &[&str] = &["execute if block 2 -60 0 dirt", "setblock 2 -60 0 dirt"];
const CLEARED: &[&str] = &[
    "setblock 1 -59 0 air",
    "setblock 2 -60 0 air",
    "item replace entity @s armor.head with air",
    "attribute @s minecraft:block_break_speed base reset",
    "effect clear @s",
    "tick unfreeze",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, digs)])
}

fn walk(position: [f64; 3], on_ground: bool) -> Vec<u8> {
    play::move_player(&MovePlayer { position: Some(position), rotation: None, on_ground, horizontal_collision: false })
}

fn digs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    commands::run(session, SCENE);
    session.step("stands beside the water", &[walk(DRY, true), play::client_tick_end()], SETTLE);
    let hand = Sequence::default();
    let under = [walk(WET, true), hand.start(BESIDE_WET), hand.abort(BESIDE_WET), play::client_tick_end()];
    session.step("steps under the water with Aqua Affinity, digs at once and lets go", &under, SETTLE);
    commands::run(session, DUG);
    let floating = [walk(FLOATING, false), hand.start(BESIDE_WET), hand.abort(BESIDE_WET), play::client_tick_end()];
    session.step("floats off the floor, digs at once and lets go", &floating, SETTLE);
    commands::run(session, DUG);
    session.step("steps back out", &[walk(DRY, true), play::client_tick_end()], SETTLE);
    commands::run(session, CLEARED);
}
