use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "villager-food";
const SETTLE: Duration = Duration::from_millis(1500);
const PICKUP_TICKS: u64 = 10;
const SETUP: &[&str] = &["tp @s 0.5 -60 -6.5 0 0", "gamerule spawn_mobs false", "tick freeze"];
const MEAL: &str = "function pantry:serve";
const LOOKS: &[&str] = &[
    r#"tellraw @s {"nbt":"Inventory","entity":"@e[type=villager,tag=fed]"}"#,
    r#"tellraw @s {"nbt":"Inventory","entity":"@e[type=villager,tag=unfed]"}"#,
    "execute store result score @s pantry if entity @e[type=item]",
    "scoreboard players get @s pantry",
];
const DONE: &[&str] = &["scoreboard objectives remove pantry", "gamerule spawn_mobs true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, serve)])
}

fn serve(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &["scoreboard objectives add pantry dummy"]);
    let served = synced_command(session, MEAL, SETTLE);
    step_ticks_in_phase(session, served, PICKUP_TICKS);
    run(session, LOOKS);
    run(session, DONE);
}
