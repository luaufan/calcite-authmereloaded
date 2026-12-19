use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::{run, step_ticks, step_ticks_at_once};
use super::interaction::{select, turn};
use super::join::Session;
use super::mobs::use_on;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "happy-ghasts";

const SETTLE: Duration = Duration::from_millis(1500);
const HAPPY_GHAST: &str = "minecraft:happy_ghast";
const HARNESS: i16 = 0;
const SNOWBALL: i16 = 1;
const SHEARS: i16 = 2;
const BABY_HARNESS: i16 = 3;
const EMPTY: i16 = 8;
const SETTLE_TICKS: u64 = 20;
const AGING_TICKS: u64 = 50;
const AWAY_TICKS: u64 = 5;
const RIDDEN_TICKS: u64 = 3;
const DEATH_TICKS: u64 = 25;
const HEAL_TICKS: u64 = 40;
const DISPENSE_TICKS: u64 = 5;
const CURE_TICKS: u64 = 5;
const RANDOM_TICK_WINDOW: u64 = 20;
const HYDRATION_TICKS: u64 = 5020;
const RIDER_TILT: [f32; 2] = [0.0, 30.0];
const RIDER_TURN: [f32; 2] = [90.0, 30.0];
const TURNING: Duration = Duration::from_secs(12);

const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 0 0",
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "fill -14 -61 -14 14 -61 14 minecraft:stone",
    "give @s minecraft:white_harness",
    "give @s minecraft:snowball 4",
    "give @s minecraft:shears",
    "give @s minecraft:blue_harness",
    "tick freeze",
];
const HERD: &[&str] = &[
    r#"summon happy_ghast 6.5 -60 0.5 {NoAI:1b,UUID:[I;7,16,1,1],Tags:["bare"]}"#,
    r#"summon happy_ghast -5.5 -60 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,1,2],equipment:{body:{id:"minecraft:red_harness"}},Tags:["harnessed"]}"#,
    r#"summon happy_ghast 0.5 -60 4.5 {NoAI:1b,UUID:[I;7,16,1,3],Age:-24000,Tags:["baby"]}"#,
    r#"summon happy_ghast 0.5 -60 -8.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,1,4],still_timeout:5,Tags:["still"]}"#,
    r#"summon happy_ghast 0.5 -60 12.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,1,5],Age:-2,Tags:["grower"]}"#,
];
const SIZES: &[&str] = &[
    "execute at @e[tag=bare,limit=1] positioned ~ ~3.99 ~ if entity @e[tag=bare,dx=0,dy=0,dz=0]",
    "execute at @e[tag=bare,limit=1] positioned ~ ~4.01 ~ if entity @e[tag=bare,dx=0,dy=0,dz=0]",
    "execute at @e[tag=bare,limit=1] positioned ~1.99 ~ ~ if entity @e[tag=bare,dx=0,dy=0,dz=0]",
    "execute at @e[tag=bare,limit=1] positioned ~2.01 ~ ~ if entity @e[tag=bare,dx=0,dy=0,dz=0]",
    "execute at @e[tag=baby,limit=1] positioned ~ ~0.94 ~ if entity @e[tag=baby,dx=0,dy=0,dz=0]",
    "execute at @e[tag=baby,limit=1] positioned ~ ~0.96 ~ if entity @e[tag=baby,dx=0,dy=0,dz=0]",
    "execute at @e[tag=baby,limit=1] positioned ~0.47 ~ ~ if entity @e[tag=baby,dx=0,dy=0,dz=0]",
    "execute at @e[tag=baby,limit=1] positioned ~0.48 ~ ~ if entity @e[tag=baby,dx=0,dy=0,dz=0]",
    "execute at @e[tag=grower,limit=1] positioned ~ ~3.99 ~ if entity @e[tag=grower,dx=0,dy=0,dz=0]",
    "data get entity @e[tag=grower,limit=1] Age",
    "data get entity @e[tag=still,limit=1] still_timeout",
    "data get entity @e[tag=bare,limit=1] still_timeout",
    "data get entity @e[tag=bare,limit=1] home_radius",
    "data get entity @e[tag=harnessed,limit=1] equipment",
];
const STILL_LATER: &[&str] = &["data get entity @e[tag=still,limit=1] still_timeout"];
const CLIMB: &[&str] = &["execute at @e[tag=bare,limit=1] run tp @s ~ ~4 ~"];
const CLIMBED: &[&str] = &[
    "data get entity @e[tag=bare,limit=1] still_timeout",
    "execute at @e[tag=bare,limit=1] run tp @s ~-6 ~ ~",
];
const LEFT: &[&str] = &["data get entity @e[tag=bare,limit=1] still_timeout"];
const SEAT: &[&str] = &["data get entity @s Pos", "data get entity @e[tag=bare,limit=1] still_timeout"];
const RIDDEN: &[&str] = &["data get entity @e[tag=bare,limit=1] Rotation", "data get entity @e[tag=bare,limit=1] equipment"];
const HOME: &[&str] = &["tp @s 0.5 -60 0.5 0 0"];
const CROWD: &[&str] = &[
    r#"summon pig 0.5 -60 -14.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,3,1],Tags:["crowd","first"]}"#,
    r#"summon pig 1.5 -60 -14.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,3,2],Tags:["crowd","second"]}"#,
    r#"summon pig 2.5 -60 -14.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,3,3],Tags:["crowd","third"]}"#,
    r#"summon pig 3.5 -60 -14.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,3,4],Tags:["crowd","fourth"]}"#,
    "ride @e[tag=first,limit=1] mount @e[tag=bare,limit=1]",
    "ride @e[tag=second,limit=1] mount @e[tag=bare,limit=1]",
    "ride @e[tag=third,limit=1] mount @e[tag=bare,limit=1]",
    "ride @e[tag=fourth,limit=1] mount @e[tag=bare,limit=1]",
    "data get entity @e[tag=first,limit=1] Pos",
    "data get entity @e[tag=second,limit=1] Pos",
    "data get entity @e[tag=third,limit=1] Pos",
    "data get entity @e[tag=fourth,limit=1] Pos",
];
const SCATTER: &[&str] = &[
    "ride @e[tag=fourth,limit=1] dismount",
    "data get entity @e[tag=fourth,limit=1] Pos",
    "ride @e[tag=first,limit=1] dismount",
    "ride @e[tag=second,limit=1] dismount",
    "ride @e[tag=third,limit=1] dismount",
    "data get entity @e[tag=bare,limit=1] still_timeout",
    "kill @e[tag=crowd]",
];
const HURT: &[&str] = &["damage @e[tag=baby,limit=1] 3 minecraft:generic", "damage @e[tag=grower,limit=1] 3 minecraft:generic", "weather rain"];
const HEALED: &[&str] = &[
    "weather clear",
    "data get entity @e[tag=baby,limit=1] Health",
    "data get entity @e[tag=grower,limit=1] Health",
    "data get entity @e[tag=baby,limit=1] Age",
];
const DISPENSER: &[&str] = &[
    r#"summon happy_ghast 12.5 -60 0.5 {NoAI:1b,Silent:1b,UUID:[I;7,16,1,6],Tags:["dispensed"]}"#,
    r#"setblock 9 -60 0 minecraft:dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:lime_harness",count:1}]}"#,
    "setblock 9 -59 0 minecraft:redstone_block",
];
const DISPENSED: &[&str] = &["data get entity @e[tag=dispensed,limit=1] equipment", "data get block 9 -60 0 Items"];
const CURE: &[&str] = &[
    r#"summon happy_ghast 0.5 -60 -22.5 {NoAI:1b,UUID:[I;7,16,1,7],Tags:["carrier"],Passengers:[{id:"minecraft:zombie_villager",NoAI:1b,Silent:1b,ConversionTime:3,UUID:[I;7,16,4,1],VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:desert"}}]}"#,
];
const CURED: &[&str] = &[
    "data get entity @e[tag=carrier,limit=1] still_timeout",
    "data get entity @e[tag=carrier,limit=1] Passengers[0].id",
    "kill @e[type=villager]",
];
const LOOKS: &[&str] = &[
    "data get entity @e[tag=bare,limit=1] equipment",
    "data get entity @e[tag=harnessed,limit=1] equipment",
    "data get entity @e[tag=baby,limit=1] equipment",
    "data get entity @e[tag=still,limit=1] still_timeout",
    "data get entity @e[tag=bare,limit=1] still_timeout",
    "data get entity @e[tag=grower,limit=1] home_radius",
    "data get entity @e[tag=bare,limit=1] home_radius",
    "data merge entity @e[tag=still,limit=1] {still_timeout:0}",
    "data get entity @e[tag=still,limit=1] still_timeout",
    "data merge entity @e[tag=still,limit=1] {still_timeout:7}",
    "data get entity @e[tag=still,limit=1] still_timeout",
];
const CLEARED: &[&str] = &["kill @e[type=happy_ghast]", "kill @e[type=pig]"];
const ITEMS_CLEARED: &[&str] = &["kill @e[type=item]"];
const SOAKED: &[&str] = &["setblock 3 -60 -4 minecraft:dried_ghast[waterlogged=true,hydration=2,facing=west]"];
const SOAKED_CHECK: &[&str] = &["execute if block 3 -60 -4 minecraft:dried_ghast[waterlogged=true,hydration=3,facing=west]"];
const DRYING: &[&str] = &["setblock 3 -60 -4 minecraft:dried_ghast[waterlogged=false,hydration=2,facing=west]"];
const DRYING_CHECK: &[&str] = &[
    "execute if block 3 -60 -4 minecraft:dried_ghast[waterlogged=false,hydration=1,facing=west]",
    "setblock 3 -60 -4 minecraft:air",
];
const HATCHING: &[&str] = &["forceload add 384 -16 431 31", "setblock 408 -60 8 minecraft:dried_ghast[waterlogged=true,hydration=3,facing=east]"];
const HATCHED: &[&str] = &[
    "execute if block 408 -60 8 minecraft:air",
    "execute if entity @e[type=happy_ghast,x=398,y=-70,z=-2,dx=20,dy=30,dz=20]",
    "data get entity @e[type=happy_ghast,limit=1,x=408,y=-60,z=8,distance=..20] Age 0.001",
    "data get entity @e[type=happy_ghast,limit=1,x=408,y=-60,z=8,distance=..20] PersistenceRequired",
    "data get entity @e[type=happy_ghast,limit=1,x=408,y=-60,z=8,distance=..20] Health",
    "kill @e[type=happy_ghast,x=408,y=-60,z=8,distance=..20]",
];
const UNLOADED: &[&str] = &["forceload remove 384 -16 431 31"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, flock)])
}

fn flock(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let mut herd = Vec::new();
    for summon in HERD {
        run(session, &[summon]);
        herd.push(last_spawned(session, HAPPY_GHAST));
        step_ticks(session, 1);
    }
    step_ticks_at_once(session, SETTLE_TICKS);
    run(session, SIZES);
    step_ticks_at_once(session, AGING_TICKS);
    run(session, STILL_LATER);
    climb(session);
    ride(session, herd[0]);
    crowd(session, herd[0]);
    groom(session, herd[1], herd[2]);
    heal(session);
    dispense(session);
    cure(session);
    run(session, LOOKS);
    run(session, CLEARED);
    step_ticks_at_once(session, DEATH_TICKS);
    run(session, ITEMS_CLEARED);
    hydrate(session);
}

fn climb(session: &mut Session) {
    run(session, CLIMB);
    step_ticks(session, 1);
    run(session, CLIMBED);
    step_ticks_at_once(session, AWAY_TICKS);
    run(session, LEFT);
}

fn ride(session: &mut Session, bare: i32) {
    session.step("offers the bare happy ghast an empty hand", &[select(EMPTY), use_on(bare)], SETTLE);
    session.step("harnesses it", &[select(HARNESS), use_on(bare)], SETTLE);
    session.step("boards it", &[select(EMPTY), use_on(bare)], SETTLE);
    run(session, SEAT);
    session.step("tilts while riding", &turn(RIDER_TILT, false), SETTLE);
    step_ticks(session, RIDDEN_TICKS);
    run(session, RIDDEN);
    session.transcript.hidden_movers.push(bare);
    session.step("turns while riding", &turn(RIDER_TURN, false), TURNING);
    run(session, RIDDEN);
    session.transcript.hidden_movers.retain(|mover| *mover != bare);
    session.step("sneaks off", &[play::player_input(true)], SETTLE);
    session.step("stands up", &[play::player_input(false)], SETTLE);
    run(session, SEAT);
    run(session, HOME);
    step_ticks(session, 1);
}

fn crowd(session: &mut Session, bare: i32) {
    run(session, CROWD);
    session.step("tries to board the full happy ghast", &[use_on(bare)], SETTLE);
    run(session, SCATTER);
    step_ticks_at_once(session, DEATH_TICKS);
}

fn groom(session: &mut Session, harnessed: i32, baby: i32) {
    session.step("shears the harness off", &[select(SHEARS), use_on(harnessed)], SETTLE);
    session.step("offers the baby a harness", &[select(BABY_HARNESS), use_on(baby)], SETTLE);
    session.step("feeds the baby a snowball", &[select(SNOWBALL), use_on(baby)], SETTLE);
    session.step("feeds it another", &[use_on(baby)], SETTLE);
}

fn heal(session: &mut Session) {
    run(session, HURT);
    step_ticks_at_once(session, HEAL_TICKS);
    run(session, HEALED);
}

fn dispense(session: &mut Session) {
    run(session, DISPENSER);
    step_ticks_at_once(session, DISPENSE_TICKS);
    run(session, DISPENSED);
}

fn cure(session: &mut Session) {
    session.transcript.mask_hatched = true;
    run(session, CURE);
    for _ in 0..CURE_TICKS {
        step_ticks(session, 1);
    }
    run(session, CURED);
    step_ticks_at_once(session, DEATH_TICKS);
    session.transcript.mask_hatched = false;
}

fn hydrate(session: &mut Session) {
    soak(session, SOAKED);
    run(session, SOAKED_CHECK);
    soak(session, DRYING);
    run(session, DRYING_CHECK);
    soak(session, HATCHING);
    run(session, HATCHED);
    step_ticks_at_once(session, DEATH_TICKS);
    run(session, UNLOADED);
}

fn soak(session: &mut Session, placed: &[&str]) {
    run(session, placed);
    run(session, &["gamerule random_tick_speed 4096"]);
    step_ticks_at_once(session, RANDOM_TICK_WINDOW);
    run(session, &["gamerule random_tick_speed 0", "tick rate 1000"]);
    step_ticks_at_once(session, HYDRATION_TICKS);
    run(session, &["tick rate 20"]);
}
