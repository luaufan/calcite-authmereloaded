use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "armor-attributes";
const SETUP: &[&str] = &["tp @s 0.5 -60 4.5 0 0", "tick freeze"];
const ATTRIBUTES: [&str; 3] = ["oxygen_bonus", "sneaking_speed", "water_movement_efficiency"];
const DRESSED: &[&str] = &[
    r#"item replace entity @s armor.head with diamond_helmet[enchantments={"minecraft:respiration":3}]"#,
    r#"item replace entity @s armor.legs with diamond_leggings[enchantments={"minecraft:swift_sneak":2}]"#,
    r#"item replace entity @s armor.feet with diamond_boots[enchantments={"minecraft:depth_strider":3}]"#,
    "tick step 1",
];
const SWAPPED: &[&str] = &[
    "item replace entity @s armor.head with air",
    r#"item replace entity @s armor.legs with iron_leggings[enchantments={"minecraft:swift_sneak":3}]"#,
    r#"item replace entity @s weapon.offhand with diamond_boots[enchantments={"minecraft:depth_strider":1}]"#,
    "tick step 1",
];
const DONE: &[&str] = &["clear"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, dress)])
}

fn read(session: &mut Session) {
    let looks: Vec<String> = ATTRIBUTES.iter().map(|attribute| format!("attribute @s minecraft:{attribute} get")).collect();
    run(session, &looks.iter().map(String::as_str).collect::<Vec<_>>());
}

fn dress(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, DRESSED);
    read(session);
    run(session, SWAPPED);
    read(session);
    run(session, DONE);
}
