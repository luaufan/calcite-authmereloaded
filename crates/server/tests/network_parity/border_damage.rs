use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "border-damage";
const ONE_HIT: Duration = Duration::from_millis(300);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "worldborder center 0.5 0.5",
    "worldborder set 10",
    "worldborder damage buffer 2",
    "worldborder damage amount 1.5",
    "gamemode survival",
];
const OUTSIDE: [&str; 3] = ["tp @s 9.5 -60 0.5 0 0", "tp @s 6.5 -60 0.5 0 0", "tp @s 0.5 -60 -14.5 0 0"];
const INSIDE: &[&str] = &["tp @s 0.5 -60 0.5 0 0", "data get entity @s Health"];
const DONE: &[&str] = &[
    "gamemode creative",
    "effect give @s instant_health 1 10",
    "worldborder set 59999968",
    "worldborder center 0 0",
    "worldborder damage buffer 5",
    "worldborder damage amount 0.2",
    "gamerule natural_health_regeneration true",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hurt_by_border)])
}

fn hurt_by_border(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for spot in OUTSIDE {
        session.step(&format!("/{spot}"), &[play::chat_command(spot)], ONE_HIT);
        run(session, INSIDE);
    }
    run(session, DONE);
}
