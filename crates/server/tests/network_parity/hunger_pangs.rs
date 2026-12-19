use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "hunger-pangs";
const STARVING: Duration = Duration::from_millis(18000);
const SETUP: &[&str] = &["gamerule advance_time false", "time set 6000", "tp @s 0.5 -60 0.5 0 0", "gamemode survival"];
const DIFFICULTIES: &[(&str, &str, &str)] = &[("easy", "damage @s 9 minecraft:starve", "starves on easy down to half health"), ("normal", "damage @s 17 minecraft:starve", "starves on normal down to half a heart")];
const LOOKS: &[&str] = &["data get entity @s foodLevel", "data get entity @s foodExhaustionLevel", "data get entity @s Health"];
const SATED: &[&str] = &["gamerule natural_health_regeneration false", "effect clear @s", "effect give @s saturation 1 20"];
const SATING: Duration = Duration::from_millis(2000);
const CLEARED: &[&str] = &["gamemode creative", "difficulty normal"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, starve)])
}

fn starve(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for (difficulty, damage, label) in DIFFICULTIES {
        run(session, &[&format!("difficulty {difficulty}"), "effect clear @s", "effect give @s saturation 1 20", "effect give @s instant_health 1 5", damage, "effect give @s hunger 15 255"]);
        session.step(label, &[play::client_tick_end()], STARVING);
        run(session, LOOKS);
    }
    run(session, SATED);
    session.step("sates the player so the food timer rests at zero before the save", &[play::client_tick_end()], SATING);
    run(session, CLEARED);
}
