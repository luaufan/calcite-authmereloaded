use std::net::SocketAddr;

use super::commands::{resave_chunks, run, wait_out_chunk_saves};
use super::dispensers::fire_all;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "dispensed-tools";

const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "tp @s 36.5 -60 36.5",
    "fill 28 -61 28 33 -61 52 minecraft:stone",
    "summon llama 30.5 -60 30.5 {NoAI:1b,Silent:1b,Tame:1b,Variant:0,Strength:3}",
    "summon llama 30.5 -60 34.5 {NoAI:1b,Silent:1b,Variant:0,Strength:3}",
    "summon llama 30.5 -60 38.5 {NoAI:1b,Silent:1b,Tame:1b,ChestedHorse:1b,Variant:0,Strength:3}",
    "summon armadillo 30.5 -60 42.5 {NoAI:1b,Silent:1b}",
    "summon armadillo 30.5 -60 46.5 {NoAI:1b,Silent:1b,Age:-24000}",
];

const FIRED: &[(&str, bool)] = &[
    ("setblock 31 -60 30 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:chest\",count:2}]}", false),
    ("setblock 32 -60 30 redstone_block", true),
    ("data get entity @e[type=llama,limit=1,sort=nearest,x=30.5,y=-60,z=30.5] ChestedHorse", false),
    ("data get block 31 -60 30 Items", false),
    ("setblock 31 -60 34 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:chest\",count:1}]}", false),
    ("setblock 32 -60 34 redstone_block", true),
    ("data get entity @e[type=llama,limit=1,sort=nearest,x=30.5,y=-60,z=34.5] ChestedHorse", false),
    ("execute if entity @e[type=item,nbt={Item:{id:\"minecraft:chest\"}}]", false),
    ("setblock 31 -60 38 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:chest\",count:1}]}", false),
    ("setblock 32 -60 38 redstone_block", true),
    ("data get block 31 -60 38 Items", false),
    ("setblock 31 -60 42 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:brush\",count:1}]}", false),
    ("setblock 32 -60 42 redstone_block", true),
    ("data get block 31 -60 42 Items", false),
    ("execute if entity @e[type=item,nbt={Item:{id:\"minecraft:armadillo_scute\"}}]", false),
    ("kill @e[type=item]", false),
    ("setblock 31 -60 46 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:brush\",count:1}]}", false),
    ("setblock 32 -60 46 redstone_block", true),
    ("data get block 31 -60 46 Items", false),
    ("setblock 31 -60 50 dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:brush\",count:1}]}", false),
    ("setblock 32 -60 50 redstone_block", true),
    ("gamerule natural_health_regeneration false", false),
    ("difficulty peaceful", false),
    ("setblock 31 -60 48 dispenser[facing=west]{Items:[{Slot:0b,id:'minecraft:zombie_spawn_egg',count:1}]}", false),
    ("setblock 32 -60 48 redstone_block", true),
    ("data get block 31 -60 48 Items", false),
    ("setblock 32 -60 42 air", false),
    ("setblock 32 -60 42 redstone_block", true),
    ("data get block 31 -60 42 Items", false),
];

const CLEARED: &[&str] = &["kill @e[type=!player]"];
const RESAVED: &[&str] = &["33 -60 30", "33 -60 40", "33 -60 50"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, dispense)])
}

fn dispense(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, SETUP);
    wait_out_chunk_saves(session);
    fire_all(session, FIRED);
    run(session, CLEARED);
    resave_chunks(session, RESAVED);
}
