use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "rule-turns";
const SETTLE: Duration = Duration::from_millis(1500);
const PERFORM_RESPAWN: i32 = 0;
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule keep_inventory true",
    "gamerule mob_drops false",
    "difficulty normal",
    "time set 6000",
    "tp @s 0.5 -60 0.5 0 0",
];
const ADVANCEMENTS: &[&str] = &[
    "gamerule show_advancement_messages false",
    "advancement grant @s only minecraft:story/mine_stone",
    "gamerule show_advancement_messages true",
    "advancement grant @s only minecraft:story/upgrade_tools",
    "advancement revoke @s everything",
];
const START: [f64; 3] = [0.5, -60.0, 0.5];
const LEAP: [f64; 3] = [15.5, -60.0, 0.5];
const MOVEMENT_OFF: &[&str] = &["gamemode survival", "gamerule player_movement_check false"];
const MOVEMENT_ON: &[&str] = &["gamerule player_movement_check true", "tp @s 0.5 -60 0.5 0 0"];
const MOVEMENT_DONE: &[&str] = &["tp @s 0.5 -60 0.5 0 0", "gamemode creative"];
const GRUDGES: &[&str] = &[
    "summon ender_pearl 0.5 -50 5.5 {NoGravity:1b}",
    "data modify entity @e[type=ender_pearl,limit=1] Owner set from entity @s UUID",
    r#"summon zombified_piglin 3.5 -60 3.5 {NoAI:1b,Silent:1b,anger_end_time:2000000000L,Tags:["grudge"]}"#,
    "data modify entity @e[tag=grudge,limit=1] angry_at set from entity @s UUID",
];
const KEPT: &[&str] = &["gamerule ender_pearls_vanish_on_death false", "gamerule forgive_dead_players false"];
const DROPPED: &[&str] = &["gamerule ender_pearls_vanish_on_death true", "gamerule forgive_dead_players true"];
const DEAD_LOOKS: &[&str] = &["execute if entity @e[type=ender_pearl]"];
const ALIVE_LOOKS: &[&str] = &[
    "execute as @e[tag=grudge] run data get entity @s angry_at",
    "execute as @e[tag=grudge] run data get entity @s anger_end_time",
    "execute if entity @e[type=ender_pearl]",
];
const GRUDGES_GONE: &[&str] = &["kill @e[type=!player]", "tp @s 0.5 -60 0.5 0 0"];
pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, turn_rules)])
}

fn at(position: [f64; 3]) -> Vec<u8> {
    play::move_player(&MovePlayer { position: Some(position), rotation: None, on_ground: true, horizontal_collision: false })
}

fn turn_rules(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, ADVANCEMENTS);
    run(session, MOVEMENT_OFF);
    session.step("leaps with the check off", &[at(LEAP), play::client_tick_end()], STEP);
    run(session, MOVEMENT_ON);
    session.step("leaps with the check on", &[at(LEAP), play::client_tick_end()], STEP);
    session.step("walks back", &[at(START), play::client_tick_end()], STEP);
    run(session, MOVEMENT_DONE);
    die_with_grudges(session, KEPT);
    die_with_grudges(session, DROPPED);
}

fn die_with_grudges(session: &mut Session, rules: &[&str]) {
    run(session, rules);
    run(session, GRUDGES);
    session.step("/kill @s", &[play::chat_command("kill @s")], SETTLE);
    run(session, DEAD_LOOKS);
    session.defer_teleports();
    session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    session.confirm_teleport();
    session.transcript.confirm_teleports = true;
    session.step("loads in", &[play::client_tick_end()], SETTLE);
    run(session, ALIVE_LOOKS);
    run(session, GRUDGES_GONE);
}
