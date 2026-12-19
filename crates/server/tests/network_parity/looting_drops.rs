use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "looting-drops";
const VICTIMS: [&str; 16] = [
    "blaze",
    "cave_spider",
    "skeleton",
    "zombie",
    "wither_skeleton",
    "rabbit",
    "drowned",
    "magma_cube",
    "ghast",
    "witch",
    "enderman",
    "guardian",
    "cow",
    "sheep",
    "squid",
    "creeper",
];
const SETUP: &[&str] = &["difficulty normal", "gamemode creative", "tp @s 16.5 -60 -1.5 0 0", "tick freeze", "gamerule send_command_feedback false"];
const SWORD: &str = r#"item replace entity @s weapon.mainhand with diamond_sword[enchantments={"minecraft:looting":3}]"#;
const BARE: &str = "item replace entity @s weapon.mainhand with air";
const LOOKS: &[&str] = &[
    "gamerule send_command_feedback true",
    r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    r#"tellraw @s {"nbt":"Value","entity":"@e[type=experience_orb]"}"#,
    "kill @e[type=item]",
    "kill @e[type=experience_orb]",
    "gamerule send_command_feedback false",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, loot)])
}

fn round(session: &mut Session, hand: &str, row: &str) {
    let summons: Vec<String> = (0..).zip(VICTIMS).map(|(index, kind)| format!("summon {kind} {}.5 -60 4.5 {{NoAI:1b,Tags:[\"{row}\"]}}", index * 2)).collect();
    run(session, &summons.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, &[hand]);
    let kills: Vec<String> = VICTIMS.iter().map(|kind| format!("damage @e[type={kind},tag={row},limit=1] 200 minecraft:player_attack by @s")).collect();
    run(session, &kills.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, LOOKS);
}

fn loot(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    round(session, SWORD, "looted");
    round(session, BARE, "bare");
    run(session, &["gamerule send_command_feedback true"]);
}
