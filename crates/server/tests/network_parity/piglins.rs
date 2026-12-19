use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::{self, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::piglin_guards::guards;
use super::piglin_riders::riders;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::last_spawned;

const SETTLE: Duration = Duration::from_millis(1500);
const DYING: Duration = Duration::from_millis(3500);
const PIGLIN: &str = "minecraft:piglin";
const HOME: &str = "tp @s 0.5 -60 0.5 0 0";

const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "team add calm",
    "team modify calm collisionRule never",
    "team join calm @s",
    HOME,
];
const UNTEAM: &str = "team remove calm";
const AWAY: &[&str] = &["tp @s 0.5 -60 -20 0 0"];
const BACK: &[&str] = &[HOME, UNTEAM];
const PLAIN: &str = r#"summon piglin 2.5 -60 0.5 {UUID:[I;7,7,9,1],NoAI:1b,Rotation:[90f,0f],Inventory:[{id:"minecraft:gold_nugget",count:3},{id:"minecraft:porkchop",count:1}],Tags:["plain"]}"#;
const BABY: &str = r#"summon piglin -1.5 -60 0.5 {UUID:[I;7,7,9,2],NoAI:1b,IsBaby:1b,Tags:["baby"]}"#;
const KINDS: &[&str] = &[
    r#"summon piglin -3.5 -60 -3.5 {UUID:[I;7,7,9,3],NoAI:1b,Silent:1b,IsImmuneToZombification:1b,CannotHunt:1b,TimeInOverworld:7,Tags:["immune"]}"#,
];
const GOLD: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:gold_ingot 3"];
const EMPTY: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:air"];
const HURTS: &[&str] = &[
    "damage @e[tag=plain,limit=1] 2 minecraft:generic",
    "damage @e[tag=baby,limit=1] 1 minecraft:magic",
    "execute as @e[type=piglin] run data merge entity @s {Silent:1b}",
];
const RECORDS: &[&str] = &[
    "data get entity @e[tag=plain,limit=1] equipment",
    "data get entity @e[tag=plain,limit=1] Brain",
    "execute if entity @e[tag=plain,nbt={PersistenceRequired:0b}]",
    "data get entity @e[tag=plain,limit=1] Inventory",
    "data get entity @e[tag=plain,limit=1] TimeInOverworld",
    "data get entity @e[tag=plain,limit=1] IsImmuneToZombification",
    "data get entity @e[tag=plain,limit=1] CannotHunt",
    "data get entity @e[tag=baby,limit=1] IsBaby",
    "data get entity @e[tag=baby,limit=1] equipment",
    "attribute @e[tag=baby,limit=1] minecraft:movement_speed get",
    "attribute @e[tag=plain,limit=1] minecraft:movement_speed get",
    "data get entity @e[tag=immune,limit=1] IsImmuneToZombification",
    "data get entity @e[tag=immune,limit=1] TimeInOverworld",
    "data get entity @e[tag=immune,limit=1] CannotHunt",
];
const LOOT: &[&str] = &["loot give @s kill @e[tag=plain,limit=1]", "clear @s"];
const SLAIN: &[&str] = &[
    "gamerule mob_drops true",
    "tick freeze",
    "damage @e[tag=plain,limit=1] 100 minecraft:generic",
    "damage @e[tag=baby,limit=1] 100 minecraft:player_attack by @s",
    "tick unfreeze",
];
const CLEAR: &[&str] = &["gamerule mob_drops false", "kill @e[type=piglin]", "kill @e[type=item]", "kill @e[type=experience_orb]"];

const CELL: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "difficulty normal",
    "gamerule advance_time false",
    "time set noon",
    "team add calm",
    "team modify calm collisionRule never",
    "team join calm @s",
    "tp @s 0.5 -60 0.5 -90 0",
    "attribute @s minecraft:knockback_resistance base set 1",
    "gamemode creative",
    "tick freeze",
];
const TRADER: &str = r#"summon piglin 1.4 -60 2.5 {UUID:[I;7,7,9,4],Silent:1b,PersistenceRequired:1b,Tags:["trader"],attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#;
const COLLECTOR: &[&str] = &[
    r#"summon piglin 0.5 -60 5.5 {UUID:[I;7,7,9,5],Silent:1b,PersistenceRequired:1b,Tags:["collector"],attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
    r#"summon piglin -5.5 -60 5.5 {UUID:[I;7,7,9,6],Silent:1b,PersistenceRequired:1b,IsBaby:1b,Tags:["toddler"],attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
];
const WARM_UP: u64 = 41;
const HELMET: &[&str] = &[
    r#"summon item 0.5 -60 5.5 {Item:{id:"minecraft:golden_helmet",count:1},PickupDelay:0s}"#,
    r#"summon item -5.5 -60 5.5 {Item:{id:"minecraft:golden_horse_armor",count:1},PickupDelay:0s}"#,
];
const NUGGETS: &[&str] = &[r#"summon item 0.5 -60 5.5 {Item:{id:"minecraft:gold_nugget",count:5},PickupDelay:0s}"#];
const PICKING: u64 = 10;
const ADMIRING: u64 = 125;
const ADMIRED: &[&str] = &[
    "data get entity @e[tag=trader,limit=1] equipment",
    "data get entity @e[tag=collector,limit=1] equipment",
    "data get entity @e[tag=collector,limit=1] Inventory",
    "execute if entity @e[tag=collector,nbt={PersistenceRequired:1b}]",
    "data get entity @e[tag=toddler,limit=1] equipment",
];
const COLLECTING: u64 = 45;
const COLLECTED: &[&str] = &["clear @s minecraft:soul_torch"];
const TRADE_GONE: &[&str] = &["kill @e[type=piglin]", "kill @e[type=item]", "attribute @s minecraft:knockback_resistance base reset", UNTEAM];
const DYING_TICKS: u64 = 25;

const PENS: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 -90 0",
    "tick freeze",
    "fill 18 -61 -2 22 -57 2 minecraft:glass hollow",
    "fill 18 -61 4 22 -57 8 minecraft:glass hollow",
    "fill 18 -61 10 22 -57 14 minecraft:glass hollow",
    "fill 18 -61 16 22 -57 20 minecraft:glass hollow",
];
const TURNING: &str = r#"summon piglin 20.5 -60 0.5 {Silent:1b,PersistenceRequired:1b,CustomName:"Snout",equipment:{mainhand:{id:"minecraft:golden_sword",count:1}},Inventory:[{id:"minecraft:gold_nugget",count:2}],attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#;
const PENNED: &[&str] = &[
    r#"summon piglin 20.5 -60 6.5 {Silent:1b,IsBaby:1b,attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
    r#"summon piglin 20.5 -60 12.5 {Silent:1b,IsImmuneToZombification:1b,attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
    r#"summon piglin 20.5 -60 18.5 {Silent:1b,NoAI:1b}"#,
];
const ALMOST: u64 = 299;
const HALFWAY: &[&str] = &[
    "execute if entity @e[type=piglin,x=20,y=-60,z=0,distance=..2,nbt={TimeInOverworld:299}]",
    "execute if entity @e[type=piglin,x=20,y=-60,z=6,distance=..2,nbt={TimeInOverworld:299}]",
    "execute if entity @e[type=piglin,x=20,y=-60,z=12,distance=..2,nbt={TimeInOverworld:0}]",
    "execute if entity @e[type=piglin,x=20,y=-60,z=18,distance=..2,nbt={TimeInOverworld:0}]",
];
const FINISH: u64 = 4;
const CONVERTED: &[&str] = &[
    "execute unless entity @e[type=piglin,x=20,y=-60,z=0,distance=..2]",
    r#"execute if entity @e[type=zombified_piglin,x=20,y=-60,z=0,distance=..2,nbt={IsBaby:0b,Silent:1b,PersistenceRequired:1b,CanPickUpLoot:1b,CustomName:"Snout",active_effects:[{id:"minecraft:nausea",amplifier:0b,duration:200}]}]"#,
    "data get entity @e[type=zombified_piglin,x=20,y=-60,z=0,distance=..2,limit=1] equipment",
    r#"execute if entity @e[type=item,x=20,y=-60,z=0,distance=..3,nbt={Item:{id:"minecraft:gold_nugget",count:2}}]"#,
    "execute if entity @e[type=zombified_piglin,x=20,y=-60,z=6,distance=..2,nbt={IsBaby:1b}]",
    "execute if entity @e[type=piglin,x=20,y=-60,z=12,distance=..2]",
    "execute if entity @e[type=piglin,x=20,y=-60,z=18,distance=..2]",
];
const THAW: &[&str] = &["tick unfreeze"];
const PENS_GONE: &[&str] = &["kill @e[type=zombified_piglin]", "kill @e[type=piglin]", "kill @e[type=item]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios(
        (vanilla, None),
        (ours, None),
        "piglins",
        &[(OPERATOR, herd), (OPERATOR, trade), (OPERATOR, conversion), (OPERATOR, guards), (OPERATOR, riders)],
    )
}

fn summon(session: &mut Session, commands: &[&str]) -> i32 {
    commands::run(session, commands);
    last_spawned(session, PIGLIN)
}

fn use_on(target: i32) -> Vec<u8> {
    play::interact(&play::InteractRequest { entity: target, hand: 0, location: [0.0, 0.5, 0.0], secondary: false })
}

fn herd(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    commands::run(session, SETUP);
    let plain = summon(session, &[PLAIN]);
    let baby = summon(session, &[BABY]);
    commands::run(session, HURTS);
    commands::run(session, GOLD);
    session.step("gives a piglin gold", &[use_on(plain)], SETTLE);
    session.step("offers gold to a baby piglin", &[use_on(baby)], SETTLE);
    session.step("offers gold to an admiring piglin", &[use_on(plain)], SETTLE);
    commands::run(session, EMPTY);
    commands::run(session, KINDS);
    commands::run(session, RECORDS);
    commands::run(session, LOOT);
    commands::run(session, AWAY);
    commands::run(session, SLAIN);
    session.step("waits for the slain to drop", &[], DYING);
    commands::run(session, CLEAR);
    session.step("waits for the herd to die", &[], DYING);
    commands::run(session, BACK);
}

fn trade(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.mask_mob_heads = true;
    session.transcript.scattered_drops = true;
    commands::run(session, CELL);
    let summoned = synced_command(session, TRADER, SETTLE);
    let trader = last_spawned(session, PIGLIN);
    commands::run(session, COLLECTOR);
    step_ticks_in_phase(session, summoned, WARM_UP);
    commands::run(session, GOLD);
    session.step("gives the trader gold", &[use_on(trader)], SETTLE);
    commands::run(session, HELMET);
    step_ticks_in_phase(session, summoned, PICKING);
    commands::run(session, NUGGETS);
    step_ticks_in_phase(session, summoned, ADMIRING);
    commands::run(session, ADMIRED);
    step_ticks_in_phase(session, summoned, COLLECTING);
    commands::run(session, COLLECTED);
    session.transcript.hide_system_chat = true;
    commands::run(session, TRADE_GONE);
    step_ticks_in_phase(session, summoned, DYING_TICKS);
}

fn conversion(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    commands::run(session, PENS);
    let summoned = synced_command(session, TURNING, SETTLE);
    commands::run(session, PENNED);
    step_ticks_in_phase(session, summoned, ALMOST);
    commands::run(session, HALFWAY);
    step_ticks_in_phase(session, summoned, FINISH);
    commands::run(session, CONVERTED);
    session.transcript.hide_system_chat = true;
    commands::run(session, PENS_GONE);
    step_ticks_in_phase(session, summoned, DYING_TICKS);
    commands::run(session, THAW);
}
