use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "brittle-ice";

const SETTLE: Duration = Duration::from_millis(1500);
const STAND: [f64; 3] = [0.5, -60.0, 0.5];
const ON_ICE: [f64; 3] = [2.5, -60.0, 0.5];
const SCENE: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "time set 18000",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill -2 -63 -10 14 -63 10 stone",
    "fill -2 -61 -2 1 -61 2 stone",
    "setblock 2 -61 0 brittle_ice",
];
const GRIEFING: &[&str] = &[
    "fill 4 -61 -1 6 -61 1 brittle_ice",
    r#"summon pig 5.5 -60 0.5 {NoAI:1b,Silent:1b,Tags:["cracker"]}"#,
];
const IMMUNE: &[&str] = &[
    "fill 4 -61 5 6 -61 7 brittle_ice",
    r#"summon stray 5.5 -60 6.5 {NoAI:1b,Silent:1b,Tags:["immune"],equipment:{head:{id:"minecraft:leather_helmet",count:1}}}"#,
];
const CALM: &[&str] = &[
    "gamerule mob_griefing false",
    "fill 4 -61 -7 6 -61 -5 brittle_ice",
    r#"summon pig 5.5 -60 -6.5 {NoAI:1b,Silent:1b,Tags:["calm"]}"#,
    "tick step 40",
    "execute if block 5 -61 -6 brittle_ice[age=0]",
    "gamerule mob_griefing true",
];
const CHECKS: &[&str] = &[
    "tick step 100",
    "execute if block 5 -61 0 air",
    "execute if block 4 -61 0 brittle_ice[age=1]",
    "execute if block 5 -61 6 brittle_ice[age=0]",
];
const PISTON: &[&str] = &[
    "setblock 9 -60 3 piston[facing=east]",
    "setblock 10 -60 3 brittle_ice",
    "setblock 8 -60 3 redstone_block",
    "tick step 5",
];
const WATERFALL: &[&str] = &[
    "fill 12 -58 -8 12 -52 -8 brittle_ice",
    "setblock 11 -52 -8 water",
    "tick step 30",
    r#"summon item 11.5 -55 -7.5 {Item:{id:"minecraft:cobblestone"},PickupDelay:32767s,Tags:["falling"]}"#,
    "tick step 3",
    "data get entity @e[type=item,tag=falling,limit=1] Motion",
    "fill 3 -60 -16 19 -50 0 air",
];
const CLEANUP: &[&str] = &[
    "kill @e[type=pig]",
    "kill @e[type=stray]",
    "kill @e[type=item]",
    "fill -2 -61 -10 14 -59 10 air",
    "tick unfreeze",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, crack)])
}

fn crack(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    commands(session, SCENE);
    stand(session, "stands on stone", STAND);
    commands(session, GRIEFING);
    commands(session, IMMUNE);
    commands(session, CHECKS);
    commands(session, CALM);
    stand(session, "steps onto the brittle ice", ON_ICE);
    for _ in 0..2 {
        commands(session, &["tick step 30"]);
        stand(session, "keeps standing on the brittle ice", ON_ICE);
    }
    stand(session, "steps back onto stone", STAND);
    commands(session, &["tick step 30"]);
    session.step("checks the player's block", &[play::chat_command("execute if block 2 -61 0 brittle_ice[age=3]")], SETTLE);
    commands(session, PISTON);
    commands(session, WATERFALL);
    commands(session, CLEANUP);
}

fn stand(session: &mut Session, label: &str, position: [f64; 3]) {
    let at = MovePlayer { position: Some(position), rotation: None, on_ground: true, horizontal_collision: false };
    session.step(label, &[play::move_player(&at), play::client_tick_end()], SETTLE);
}

fn commands(session: &mut Session, commands: &[&str]) {
    for command in commands {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
}
