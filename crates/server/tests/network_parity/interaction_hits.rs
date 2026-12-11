use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::ItemAction;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::interaction::single;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "interaction-hits";
const SETTLE: Duration = Duration::from_millis(1500);
const FLIGHT_TICKS: u64 = 12;
const SCENE: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "gamerule natural_health_regeneration false",
    "fill -4 -61 -4 12 -61 4 stone",
    "tp @s 0.5 -60 0.5 -90 0",
    "item replace entity @s weapon.mainhand with iron_spear",
    "summon interaction 2.5 -60 0.5 {UUID:[I;7,7,30,1],width:1f,height:2f,response:1b}",
    "summon interaction 3.5 -60 0.5 {UUID:[I;7,7,30,2],width:1f,height:2f}",
    r#"summon pig 4.5 -60 0.5 {UUID:[I;7,7,30,3],NoAI:1b,Silent:1b,DeathLootTable:"minecraft:empty",attributes:[{id:"minecraft:max_health",base:100.0d}],Health:100.0f}"#,
];
const STABBED: &[&str] = &[
    "data get entity 00000007-0000-0007-0000-001e00000001 attack.player",
    "data get entity 00000007-0000-0007-0000-001e00000002 attack.player",
    "data get entity 00000007-0000-0007-0000-001e00000003 Health",
    "data get entity 00000007-0000-0007-0000-001e00000003 Motion",
    "kill 00000007-0000-0007-0000-001e00000003",
    "advancement revoke @s everything",
];
const RANGE: &[&str] = &[
    "item replace entity @s weapon.mainhand with air",
    "tp @s 0.5 -60 -2.5 -90 0",
    "tick freeze",
    r#"summon pig 6.5 -60 0.5 {UUID:[I;7,7,30,4],NoAI:1b,Silent:1b,DeathLootTable:"minecraft:empty",attributes:[{id:"minecraft:max_health",base:100.0d}],Health:100.0f}"#,
];
const ARROW: &str = "summon arrow 1.0 -59.5 0.5 {UUID:[I;7,7,30,5],Motion:[1.5d,0.0d,0.0d],NoGravity:1b,pickup:0b}";
const SNOWBALL: &str = "summon snowball 1.0 -59.0 0.5 {UUID:[I;7,7,30,6],Motion:[1.0d,0.0d,0.0d],NoGravity:1b}";
const SHOT: &[&str] = &[
    "data get entity 00000007-0000-0007-0000-001e00000004 Health",
    "data get entity 00000007-0000-0007-0000-001e00000004 HurtTime",
    "data get entity 00000007-0000-0007-0000-001e00000001 attack.player",
    "kill @e[type=#minecraft:arrows]",
    "kill @e[type=snowball]",
];
const CLEARED: &[&str] = &["kill @e[type=!player]", "advancement revoke @s everything", "tick unfreeze", "fill -4 -61 -4 12 -61 4 grass_block"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, strike)])
}

fn strike(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SCENE);
    session.step("stabs through two interactions and a pig", &[single(ItemAction::Stab)], SETTLE);
    run(session, STABBED);
    run(session, RANGE);
    for projectile in [ARROW, SNOWBALL] {
        let summoned = synced_command(session, projectile, SETTLE);
        step_ticks_in_phase(session, summoned, FLIGHT_TICKS);
        run(session, SHOT);
    }
    run(session, CLEARED);
}
