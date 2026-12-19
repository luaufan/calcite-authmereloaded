use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, InteractRequest};

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "equippable-rules";
const SETTLE: Duration = Duration::from_millis(1500);
const AHEAD: [f32; 2] = [-90.0, 0.0];
const SETUP: &[&str] = &[
    "gamerule advance_time false",
    "gamerule natural_health_regeneration false",
    "time set 18000",
    "tp @s 0.5 -60 0.5 -90 0",
    "clear",
    "gamemode survival",
    "item replace entity @s armor.head with leather_helmet",
];
const HELD: &[(&str, &str)] = &[
    ("uses a head stick that can't be swapped", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head",swappable:false}]"#),
    ("uses a head stick only zombies can wear", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head",allowed_entities:"minecraft:zombie"}]"#),
    ("uses a head stick that swaps", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head"}]"#),
];
const ZOMBIE: &str = "summon zombie 2.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[90f,0f]}";
const TARGETED: &[(&str, &str)] = &[
    ("puts a skeleton-only stick on a zombie", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head",equip_on_interact:true,allowed_entities:"minecraft:skeleton"}]"#),
    ("puts a stick that doesn't equip on interact on a zombie", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head"}]"#),
    ("puts a stick on a zombie", r#"item replace entity @s weapon.mainhand with stick[equippable={slot:"head",equip_on_interact:true}]"#),
    ("puts a second stick on the same zombie", r#"item replace entity @s weapon.mainhand with blaze_rod[equippable={slot:"head",equip_on_interact:true}]"#),
];
const DISPENSERS: &[&str] = &[
    "summon armor_stand 4.5 -60 4.5",
    "summon armor_stand 4.5 -60 7.5",
    r#"setblock 3 -60 4 dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:iron_helmet",count:1,components:{"minecraft:equippable":{slot:"head",dispensable:false}}}]}"#,
    r#"setblock 3 -60 7 dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:iron_helmet",count:1}]}"#,
    "setblock 3 -61 4 redstone_block",
    "setblock 3 -61 7 redstone_block",
];
const ARMORED: &[&str] = &[
    r#"item replace entity @s armor.head with iron_helmet[equippable={slot:"head",damage_on_hurt:false}]"#,
    "item replace entity @s armor.chest with iron_chestplate",
    "damage @s 4 minecraft:mob_attack at 3.5 -60 0.5",
];
const LOOKS: &[&str] = &[
    "data get entity @s equipment",
    "data get entity @e[type=zombie,limit=1] equipment",
    "execute as @e[type=armor_stand] run data get entity @s equipment",
    "execute if entity @e[type=item]",
];
const KILLED: &[&str] = &["gamemode spectator", "kill @e[type=!player]"];
const CLEARED: &[&str] = &["kill @e[type=item]", "clear", "gamemode creative", "effect give @s instant_health 1 5"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, equip)])
}

fn equip(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    for (label, command) in HELD {
        run(session, &[command]);
        session.step(label, &[hand.use_item(MAIN_HAND, AHEAD)], SETTLE);
    }
    run(session, &["clear", ZOMBIE]);
    let zombie = last_spawned(session, "minecraft:zombie");
    let request = InteractRequest { entity: zombie, hand: 0, location: [0.0, 1.5, 0.0], secondary: false };
    for (label, command) in TARGETED {
        run(session, &[command]);
        session.step(label, &[play::interact(&request)], SETTLE);
    }
    run(session, DISPENSERS);
    session.step("lets the dispensers fire", &[play::client_tick_end()], SETTLE);
    run(session, ARMORED);
    run(session, LOOKS);
    run(session, KILLED);
    session.step("lets the bodies vanish", &[play::client_tick_end()], SETTLE);
    run(session, CLEARED);
}
