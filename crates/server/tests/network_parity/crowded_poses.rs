use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "crowded-poses";
const SETTLE: Duration = Duration::from_millis(1000);
const SETUP: &[&str] = &["gamerule advance_time false", "gamerule entity_drops false", "gamerule mob_drops false", "time set 6000", "gamemode survival", "tp @s 0.5 -60 0.5 0 0"];
const CROWDS: &[(&str, &[&str])] = &[
    ("crawls under a shulker", &["summon shulker 0 -59 0 {NoAI:1b,Silent:1b,PersistenceRequired:1b}"]),
    ("stands up once the shulker is gone", &["kill @e[type=shulker]"]),
    ("crouches under a floating boat", &["summon oak_boat 0.5 -58.4 0.5 {NoGravity:1b}"]),
    ("stands up once the boat is gone", &["kill @e[type=oak_boat]"]),
    ("crouches under a floating minecart", &["summon minecart 0.5 -58.4 0.5 {NoGravity:1b}"]),
    ("stands up once the minecart is gone", &["kill @e[type=minecart]"]),
    ("crawls under a block", &["setblock 0 -59 0 stone"]),
    ("stands up once the block is gone", &["setblock 0 -59 0 air"]),
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, crowd)])
}

fn crowd(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for (label, commands) in CROWDS {
        run(session, commands);
        session.step(label, &[play::client_tick_end()], SETTLE);
    }
    run(session, &["gamemode creative", "gamerule entity_drops true"]);
}
