use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "lightning-mobs";
const SETTLE: Duration = Duration::from_millis(1500);
const STRIKE: &str = "function storm:strike";
const STORM_TICKS: u64 = 30;
const SETUP: &[&str] = &["gamerule random_tick_speed 0", "difficulty normal", "tp @s 20.5 -60 -6.5 0 0", "tick freeze"];
const LOOKS: &[&str] = &[
    "data get entity @e[tag=red,limit=1] Type",
    "data get entity @e[tag=brown,limit=1] Type",
    "data get entity @e[tag=twice,limit=1] Type",
    "data get entity @e[tag=charged,limit=1] powered",
    "execute unless entity @e[tag=struck]",
    r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    "fill 0 -60 6 42 -60 11 air replace fire",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, storm)])
}

fn storm(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let struck = synced_command(session, STRIKE, SETTLE);
    step_ticks_in_phase(session, struck, STORM_TICKS);
    run(session, LOOKS);
}
