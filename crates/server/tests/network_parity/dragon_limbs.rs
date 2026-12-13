use calcite_data::Direction;
use calcite_protocol::play::{self, UseItemRequest};

use super::commands::{self as console, command_in_phase, step_ticks_in_phase, synced_command};
use super::dragons::{HALL, LIMB_TICKS, SETTLE, finish};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;

const SEATED: &str = r#"summon ender_dragon 40.5 -50 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,8,1],Rotation:[0f,0f],Tags:["boss"]}"#;
const SEAT_TICKS: u64 = 3;
const SEATS: &[&str] = &[
    "tag @e[type=minecraft:ender_dragon,distance=..70,tag=!boss] add limb",
    "tag @e[tag=limb,distance=..70,limit=1] add seat",
    "tag @e[tag=limb,tag=!seat,distance=..70,limit=1] add fare",
    r#"summon minecart 30.5 -55 3.5 {UUID:[I;7,24,8,2],Tags:["cart"]}"#,
    r#"summon pig 30.5 -60 -2.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,8,3],Tags:["hog"]}"#,
    "ride @e[tag=cart,limit=1] mount @e[tag=seat,distance=..70,limit=1]",
    "ride @e[tag=seat,distance=..70,limit=1] mount @e[tag=cart,limit=1]",
    "data get entity @e[tag=cart,limit=1] Pos",
];
const SEATS_HELD: &[&str] = &[
    "data get entity @e[tag=cart,limit=1] Pos",
    "ride @e[tag=cart,limit=1] dismount",
    "data get entity @e[tag=cart,limit=1] Pos",
    "ride @e[tag=fare,distance=..70,limit=1] mount @e[tag=cart,limit=1]",
    "data get entity @e[tag=cart,limit=1] Passengers[0].id",
    "data get entity @e[tag=cart,limit=1] Passengers[0].Pos",
    "ride @e[tag=fare,distance=..70,limit=1] dismount",
    "data get entity @e[tag=cart,limit=1] Passengers",
    "ride @e[tag=hog,limit=1] mount @e[tag=seat,distance=..70,limit=1]",
    "data get entity @e[tag=hog,limit=1] Pos",
    "ride @e[tag=hog,limit=1] dismount",
    "data get entity @e[tag=hog,limit=1] Pos",
    "ride @s mount @e[tag=seat,distance=..70,limit=1]",
    "ride @s dismount",
    "tp @s 20.5 -60 0.5 -90 0",
];
const WATCHED: &str = r#"summon ender_dragon 40.5 -50 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,9,1],Rotation:[0f,0f],Tags:["boss"]}"#;
const WATCH_TICKS: u64 = 2;
const WATCHING: &[&str] = &[
    "tag @e[type=minecraft:ender_dragon,distance=..70,tag=!boss] add limb",
    "tag @e[tag=limb,distance=..70,limit=1] add lens",
    "spectate @e[tag=lens,distance=..70,limit=1]",
    "gamemode spectator @s",
    "spectate @e[tag=lens,distance=..70,limit=1]",
    "spectate @e[tag=lens,distance=..70,limit=1]",
    "data get entity @s Pos",
    "tp @e[tag=lens,distance=..70,limit=1] 30.5 -50 4.5",
];
const WATCH_FOLLOWED: &[&str] = &["data get entity @s Pos", "kill @e[tag=lens,distance=..70,limit=1]"];
const WATCH_OVER: &[&str] = &["data get entity @s Pos", "spectate", "gamemode creative @s"];
const STRAYED: &str = r#"summon ender_dragon 40.5 -50 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,10,1],Rotation:[0f,0f],Tags:["boss"]}"#;
const STRAYS: &[&str] = &[
    "tag @e[type=minecraft:ender_dragon,distance=..70,tag=!boss] add limb",
    "tag @e[tag=limb,distance=..70,limit=1] add stray",
    "fill 29 -60 -1 31 -58 1 minecraft:glass",
    "fill 30 -60 0 30 -58 0 minecraft:air",
    "execute if entity @e[tag=limb,distance=..70]",
    "data get entity @e[tag=stray,distance=..70,limit=1] Pos",
    "spreadplayers 30.5 0.5 0 1 under -58 false @e[tag=stray,distance=..70]",
    "data get entity @e[tag=stray,distance=..70,limit=1] Pos",
    "data get entity @e[tag=stray,distance=..70,limit=1] OnGround",
    "spreadplayers 30.5 0.5 0 1 under -58 true @e[tag=limb,distance=..70]",
    "execute if entity @e[tag=limb,x=30,y=-60,z=0,dx=0,dy=0,dz=0]",
    "execute if entity @e[tag=limb,distance=..12]",
    "fill 29 -60 -1 31 -58 1 minecraft:air",
];
const TRIGGERED: &str = r#"summon ender_dragon 40.5 -50 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,11,1],Rotation:[0f,0f],Tags:["boss"]}"#;
const TRIGGER_TICKS: u64 = 5;
const RECHECK_TICKS: u64 = 25;
const TRIGGERS: &[&str] = &[
    "fill 34 -51 -7 34 -51 2 minecraft:stone",
    "setblock 34 -50 2 minecraft:light_weighted_pressure_plate",
    "setblock 34 -50 -7 minecraft:light_weighted_pressure_plate",
    "setblock 30 -60 0 minecraft:tripwire",
    "tp @e[type=minecraft:ender_dragon,tag=!boss,distance=..70,limit=1] 30.5 -60 0.5",
    "execute if entity @e[type=minecraft:ender_dragon,tag=!boss,distance=..12]",
];
const PRESSERS: &[&str] = &[
    r#"summon armor_stand 34.5 -50 2.5 {UUID:[I;7,24,11,2],Tags:["presser"]}"#,
    r#"summon armor_stand 34.5 -50 -6.5 {UUID:[I;7,24,11,4],Tags:["presser"]}"#,
    r#"summon armor_stand 30.5 -60 0.5 {UUID:[I;7,24,11,3],Tags:["presser"]}"#,
];
const TRIGGERS_PRESSED: &[&str] = &[
    "execute if block 34 -50 2 minecraft:light_weighted_pressure_plate[power=10]",
    "execute if block 34 -50 -7 minecraft:light_weighted_pressure_plate[power=1]",
    "execute if block 30 -60 0 minecraft:tripwire[powered=true]",
    "kill @e[tag=presser]",
];
const TRIGGERS_HELD: &[&str] = &[
    "execute if block 34 -50 2 minecraft:light_weighted_pressure_plate[power=9]",
    "execute if block 34 -50 -7 minecraft:light_weighted_pressure_plate[power=0]",
    "execute if block 30 -60 0 minecraft:tripwire[powered=true]",
    "tp @e[type=minecraft:ender_dragon,tag=!boss,distance=..12] 30.5 -50 8.5",
];
const TRIGGERS_FREED: &[&str] = &[
    "execute if block 30 -60 0 minecraft:tripwire[powered=false]",
    "setblock 30 -60 0 minecraft:air",
    "fill 34 -51 -7 34 -50 2 minecraft:air",
];
const BLOCKED: &str = r#"summon ender_dragon 40.5 -50 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,24,12,1],Rotation:[0f,0f],Tags:["boss"]}"#;
const BLOCKING: &[&str] = &[
    "setblock 30 -61 0 minecraft:obsidian",
    "tp @e[type=minecraft:ender_dragon,tag=!boss,distance=..70,limit=1] 30.5 -59 0.5",
    "execute if entity @e[type=minecraft:ender_dragon,tag=!boss,distance=..12]",
    "tp @s 30.5 -60 3.5 180 20",
    "item replace entity @s weapon.mainhand with minecraft:end_crystal",
];
const CRYSTAL_BASE: [i32; 3] = [30, -61, 0];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const STAND: &str = "item replace entity @s weapon.mainhand with minecraft:armor_stand";
const BOAT: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:oak_boat", "tp @s 30.5 -60 0.5 0 28"];
const BOAT_LOOK: [f32; 2] = [0.0, 28.0];
const UNBLOCKED: &[&str] = &[
    "execute if entity @e[type=!minecraft:ender_dragon,type=!minecraft:player,distance=..30]",
    "tp @e[type=minecraft:ender_dragon,tag=!boss,distance=..12] 30.5 -50 8.5",
    "tp @s 30.5 -60 3.5 180 20",
    "item replace entity @s weapon.mainhand with minecraft:end_crystal",
];
const CLEARED: &[&str] = &[
    "execute if entity @e[type=minecraft:end_crystal,distance=..30]",
    "clear @s",
    "tp @s 20.5 -60 0.5 -90 0",
    "setblock 30 -61 0 minecraft:grass_block",
];

pub(super) fn seats(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    let summoned = synced_command(session, SEATED, SETTLE);
    step_ticks_in_phase(session, summoned, LIMB_TICKS);
    console::run(session, SEATS);
    step_ticks_in_phase(session, summoned, SEAT_TICKS);
    console::run(session, SEATS_HELD);
    finish(session);
}

pub(super) fn watched(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    let summoned = synced_command(session, WATCHED, SETTLE);
    step_ticks_in_phase(session, summoned, LIMB_TICKS);
    console::run(session, WATCHING);
    step_ticks_in_phase(session, summoned, WATCH_TICKS);
    console::run(session, WATCH_FOLLOWED);
    step_ticks_in_phase(session, summoned, WATCH_TICKS);
    console::run(session, WATCH_OVER);
    finish(session);
}

pub(super) fn strays(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    let summoned = synced_command(session, STRAYED, SETTLE);
    step_ticks_in_phase(session, summoned, LIMB_TICKS);
    console::run(session, STRAYS);
    finish(session);
}

pub(super) fn triggers(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    let summoned = synced_command(session, TRIGGERED, SETTLE);
    step_ticks_in_phase(session, summoned, LIMB_TICKS);
    console::run(session, TRIGGERS);
    for presser in PRESSERS {
        command_in_phase(session, summoned, presser, SETTLE);
    }
    step_ticks_in_phase(session, summoned, TRIGGER_TICKS);
    console::run(session, TRIGGERS_PRESSED);
    step_ticks_in_phase(session, summoned, RECHECK_TICKS);
    console::run(session, TRIGGERS_HELD);
    step_ticks_in_phase(session, summoned, RECHECK_TICKS);
    console::run(session, TRIGGERS_FREED);
    finish(session);
}

pub(super) fn blocked(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    console::run(session, HALL);
    let summoned = synced_command(session, BLOCKED, SETTLE);
    step_ticks_in_phase(session, summoned, LIMB_TICKS);
    console::run(session, BLOCKING);
    let clicks = Sequence::default();
    session.step("can't set a crystal in the parts", &[clicks.click(MAIN_HAND, CRYSTAL_BASE, Direction::Up, TOP)], SETTLE);
    console::run(session, &[STAND]);
    session.step("can't place a stand in the parts", &[clicks.click(MAIN_HAND, CRYSTAL_BASE, Direction::Up, TOP)], SETTLE);
    console::run(session, BOAT);
    let [yaw, pitch] = BOAT_LOOK;
    session.step("can't place a boat from inside a part", &[play::use_item(&UseItemRequest { hand: 0, sequence: clicks.next(), yaw, pitch })], SETTLE);
    console::run(session, UNBLOCKED);
    session.step("sets a crystal once the part is away", &[clicks.click(MAIN_HAND, CRYSTAL_BASE, Direction::Up, TOP)], SETTLE);
    console::run(session, CLEARED);
    finish(session);
}
