use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "attack-charge";
const RECHARGE: Duration = Duration::from_millis(3000);
const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    r#"summon pig 0.5 -60 2.5 {NoAI:1b,Silent:1b,UUID:[I;7,31,1,1],Health:10f,attributes:[{id:"minecraft:knockback_resistance",base:1.0d},{id:"minecraft:max_health",base:100.0d}]}"#,
    "data merge entity @e[type=pig,limit=1] {Health:100f}",
];
const WEAPONS: [&str; 3] = [
    r#"stick[minimum_attack_charge=1.0,attribute_modifiers=[{type:"minecraft:attack_speed",amount:-3.5d,operation:"add_value",id:"charge:slow",slot:"mainhand"},{type:"minecraft:attack_damage",amount:4.0d,operation:"add_value",id:"charge:hard",slot:"mainhand"}]]"#,
    r#"stick[minimum_attack_charge=0.1,attribute_modifiers=[{type:"minecraft:attack_speed",amount:-3.5d,operation:"add_value",id:"charge:slow",slot:"mainhand"},{type:"minecraft:attack_damage",amount:4.0d,operation:"add_value",id:"charge:hard",slot:"mainhand"}]]"#,
    "iron_sword",
];
const LOOKS: &[&str] = &["data get entity @e[type=pig,limit=1] Health", "data get entity @e[type=pig,limit=1] HurtTime"];
const KILLED: &[&str] = &["gamerule mob_drops false", "kill @e[type=pig]", "gamerule mob_drops true"];
const DONE: &[&str] = &["clear", "gamemode creative"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, swing)])
}

fn swing(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let pig = last_spawned(session, "minecraft:pig");
    for weapon in WEAPONS {
        run(session, &[&format!("item replace entity @s weapon.mainhand with {weapon}")]);
        session.step("waits for a full charge", &[play::client_tick_end()], RECHARGE);
        session.step("hits twice in one tick", &[play::attack(pig), play::attack(pig)], RECHARGE);
        run(session, LOOKS);
    }
    run(session, KILLED);
    session.step("lets the pig vanish", &[play::client_tick_end()], RECHARGE);
    run(session, DONE);
}
