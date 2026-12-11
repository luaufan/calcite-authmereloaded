use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "rule-flips";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &[
    "gamerule advance_time false",
    "gamerule random_tick_speed 0",
    "time set 6000",
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode survival",
];
const DAMAGES: &[&str] = &[
    "gamerule fire_damage false",
    "damage @s 2 minecraft:in_fire",
    "damage @s 2 minecraft:lava",
    "gamerule fire_damage true",
    "gamerule drowning_damage false",
    "damage @s 2 minecraft:drown",
    "gamerule drowning_damage true",
    "gamerule fall_damage false",
    "damage @s 2 minecraft:fall",
    "damage @s 2 minecraft:fly_into_wall",
    "gamerule fall_damage true",
    "gamerule freeze_damage false",
    "damage @s 2 minecraft:freeze",
    "gamerule freeze_damage true",
    "damage @s 2 minecraft:freeze",
    "effect give @s instant_health 1 5",
];
const LAVA: &[&str] = &[
    "fill 0 -61 6 4 -61 8 stone",
    "fill 0 -60 6 0 -60 8 stone",
    "fill 4 -60 6 4 -60 8 stone",
    "fill 0 -60 6 4 -60 6 stone",
    "fill 0 -60 8 4 -60 8 stone",
    "gamerule lava_source_conversion true",
    "setblock 1 -60 7 lava",
    "setblock 3 -60 7 lava",
];
const LAVA_LOOKS: &[&str] = &["execute if block 2 -60 7 lava[level=0]", "gamerule lava_source_conversion false", "fill 1 -60 7 3 -60 7 air"];
const COMMAND_BLOCKS: &[&str] = &[
    r#"setblock 0 -60 -6 command_block{Command:"time query daytime",auto:1b}"#,
    "setblock 0 -60 -6 air",
    "gamerule command_block_output false",
    r#"setblock 0 -60 -6 command_block{Command:"time query daytime",auto:1b}"#,
    "setblock 0 -60 -6 air",
    "gamerule command_block_output true",
    "time query daytime",
];
const TARGETS: &[&str] = &[
    "setblock 6 -61 12 end_stone",
    "setblock 6 -60 12 chorus_flower",
    "setblock 6 -60 14 decorated_pot",
    "setblock 6 -60 16 pointed_dripstone[vertical_direction=up,thickness=tip]",
    "gamerule projectiles_can_break_blocks false",
];
const SHOTS: &[(&str, &str)] = &[
    ("a snowball hits a chorus flower while projectiles can't break blocks", "summon snowball 3.5 -59.5 12.5 {Motion:[0.5d,0.0d,0.0d],NoGravity:1b}"),
    ("a snowball hits a pot while projectiles can't break blocks", "summon snowball 3.5 -59.7 14.5 {Motion:[0.5d,0.0d,0.0d],NoGravity:1b}"),
    ("a trident hits dripstone while projectiles can't break blocks", "summon trident 3.5 -59.8 16.5 {Motion:[1.0d,0.0d,0.0d],NoGravity:1b}"),
];
const SHOT_LOOKS: &[&str] = &[
    "execute if block 6 -60 12 chorus_flower",
    "execute if block 6 -60 14 decorated_pot",
    "execute if block 6 -60 16 pointed_dripstone",
    "kill @e[type=!player]",
    "gamerule projectiles_can_break_blocks true",
    "gamemode creative",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, flip)])
}

fn flip(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, DAMAGES);
    run(session, LAVA);
    session.step("lets the lava flow", &[play::client_tick_end()], SETTLE);
    run(session, LAVA_LOOKS);
    for command in COMMAND_BLOCKS {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
    run(session, TARGETS);
    for (label, command) in SHOTS {
        session.step(label, &[play::chat_command(command)], SETTLE);
    }
    run(session, SHOT_LOOKS);
}
