use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "portal-rules";
const SETTLE: Duration = Duration::from_millis(1500);
const SHORT_STAY: Duration = Duration::from_millis(1000);
const LONG_STAY: Duration = Duration::from_millis(4000);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule fire_spread_radius_around_player 0",
    "gamemode creative",
    "fill -4 -60 -1 -4 -55 3 obsidian",
    "fill -4 -59 0 -4 -56 2 nether_portal[axis=z]",
    "tp @s -2.5 -60 1.5 90 0",
    "gamerule allow_entering_nether_using_portals false",
    "advancement grant @s only minecraft:nether/explore_nether minecraft:nether_wastes",
];
const BESIDE_PORTAL: [f64; 3] = [-2.5, -60.0, 1.5];
const IN_PORTAL: [f64; 3] = [-3.5, -59.0, 1.5];
const LOOKS: &[&str] = &["data get entity @s Dimension", "data get entity @s Pos"];
const DELAYED: &[&str] = &["gamerule allow_entering_nether_using_portals true", "gamerule players_nether_portal_creative_delay 60"];
const SURVIVAL: &[&str] = &[
    "execute in minecraft:overworld run tp @s -2.5 -60 1.5 90 0",
    "gamemode survival",
    "gamerule players_nether_portal_default_delay 30",
];
const DONE: &[&str] = &[
    "gamemode creative",
    "gamerule players_nether_portal_default_delay 80",
    "gamerule players_nether_portal_creative_delay 0",
    "execute in minecraft:overworld run tp @s 0.5 -60 0.5 0 0",
    "fill -4 -60 -1 -4 -55 3 air",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, try_portal)])
}

fn at(position: [f64; 3]) -> [Vec<u8>; 2] {
    let movement = MovePlayer { position: Some(position), rotation: None, on_ground: true, horizontal_collision: false };
    [play::move_player(&movement), play::client_tick_end()]
}

fn try_portal(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    session.step("steps into a barred portal", &at(IN_PORTAL), SETTLE);
    run(session, LOOKS);
    session.step("steps out", &at(BESIDE_PORTAL), SETTLE);
    run(session, DELAYED);
    session.step("steps into the slow portal", &at(IN_PORTAL), SHORT_STAY);
    run(session, LOOKS);
    session.step("waits in the portal", &[play::client_tick_end()], LONG_STAY);
    run(session, LOOKS);
    run(session, SURVIVAL);
    session.step("walks into the portal in survival", &at(IN_PORTAL), SHORT_STAY);
    run(session, LOOKS);
    session.step("waits in survival", &[play::client_tick_end()], LONG_STAY);
    run(session, LOOKS);
    run(session, DONE);
}
