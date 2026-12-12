use std::net::SocketAddr;
use std::time::Duration;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "worn-effects";
const SETTLE: Duration = Duration::from_millis(1000);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 0.5 0 0",
    "clear",
    "effect clear @s",
    "gamemode survival",
    "attribute @s knockback_resistance base set 1",
];
const SHOTS: &[&str] = &[
    "damage @s 4 minecraft:arrow",
    "data get entity @s Health",
    "item replace entity @s armor.chest with diamond_chestplate[enchantments={projectile_protection:4}]",
    "damage @s 4 minecraft:arrow",
    "data get entity @s Health",
    "damage @s 4 minecraft:generic",
    "data get entity @s Health",
    "item replace entity @s armor.feet with iron_boots[enchantments={protection:3}]",
    "damage @s 6 minecraft:trident",
    "data get entity @s Health",
    "item replace entity @s armor.chest with air",
    "item replace entity @s armor.feet with air",
    "effect give @s instant_health 1 5",
];
const COMPASSES: &[&str] = &[
    "setblock 5 -60 5 lodestone",
    "setblock 6 -60 5 lodestone",
    r#"item replace entity @s hotbar.1 with compass[lodestone_tracker={target:{pos:[5,-60,5],dimension:"minecraft:overworld"},tracked:true}]"#,
    r#"item replace entity @s hotbar.2 with compass[lodestone_tracker={target:{pos:[6,-60,5],dimension:"minecraft:overworld"},tracked:false}]"#,
    r#"item replace entity @s hotbar.3 with compass[lodestone_tracker={target:{pos:[6,-60,5],dimension:"minecraft:the_nether"},tracked:true}]"#,
    "setblock 5 -60 5 air",
    "setblock 6 -60 5 air",
];
const COMPASS_LOOKS: &[&str] = &[
    "data get entity @s Inventory[{Slot:1b}].components",
    "data get entity @s Inventory[{Slot:2b}].components",
    "data get entity @s Inventory[{Slot:3b}].components",
    "clear",
];
const DONE: &[&str] = &["attribute @s knockback_resistance base reset", "effect clear @s", "gamemode creative"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, wear)])
}

fn wear(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, SHOTS);
    run(session, COMPASSES);
    session.step("carries the compasses", &[], SETTLE);
    run(session, COMPASS_LOOKS);
    run(session, DONE);
}
