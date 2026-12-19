use std::net::SocketAddr;
use std::time::Duration;

use super::farm::{alone, commands, freeze};
use super::interaction::select;
use super::mobs::use_on;
use super::party::{Party, compare_parties};
use super::players::{OPERATOR, uuid_array};

const SETTLE: Duration = Duration::from_millis(1500);
const WHEAT: i16 = 0;
const MUSHROOM: i16 = 1;
const STICK: i16 = 2;
const SADDLE: i16 = 3;
const LEAD: i16 = 4;
const ARMOR: i16 = 5;
const EMPTY: i16 = 8;

const SETUP: &[&str] = &[
    "time set midnight",
    "fill ~1 ~-1 ~-6 ~12 ~-1 ~6 minecraft:stone",
    "give @s minecraft:wheat",
    "give @s minecraft:red_mushroom 2",
    "give @s minecraft:stick",
    "give @s minecraft:saddle",
    "give @s minecraft:lead 2",
    "give @s minecraft:iron_horse_armor",
];
const FIRST_STEP: &[&str] = &["tick step 20"];
const SYNC_STEP: &str = "tick step 3";
const LATER_STEP: &[&str] = &["tick step 40"];
const DISMOUNT: &[&str] = &["ride @s dismount"];
const FOAL_RIDES: &[&str] = &[
    "ride @s mount @e[tag=foal,limit=1]",
    "data get entity @s Pos[1]",
    "ride @s dismount",
    "ride @s mount @e[tag=colt,limit=1]",
    "data get entity @s Pos[1]",
    "ride @s dismount",
];
const LOOKS: &[&str] = &[
    "data get entity @e[tag=bones,limit=1] Temper",
    "data get entity @e[tag=mount,limit=1] Tame",
    "data get entity @e[tag=mount,limit=1] SkeletonTrap",
    "data get entity @e[tag=mount,limit=1] SkeletonTrapTime",
    "data get entity @e[tag=rotten,limit=1] Temper",
    "data get entity @e[tag=rotten,limit=1] PersistenceRequired",
    "data get entity @e[tag=steed,limit=1] equipment",
    "data get entity @e[tag=foal,limit=1] Age",
    "data get entity @e[tag=kept,limit=1] SkeletonTrapTime",
    "execute if entity @e[tag=trap]",
    "data get entity @e[tag=jockey,limit=1] leash",
];

fn stable() -> Vec<String> {
    let owner = uuid_array(OPERATOR);
    vec![
        "summon skeleton_horse ~3 ~ ~2 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,1],Tags:[\"bones\"]}".to_owned(),
        format!("summon skeleton_horse ~6 ~ ~2 {{NoAI:1b,Silent:1b,UUID:[I;7,9,1,2],Tame:1b,Owner:{owner},Tags:[\"mount\"]}}"),
        "summon zombie_horse ~3 ~ ~-2 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,3],Tags:[\"rotten\"]}".to_owned(),
        format!("summon zombie_horse ~6 ~ ~-2 {{NoAI:1b,Silent:1b,UUID:[I;7,9,1,4],Tame:1b,Owner:{owner},Tags:[\"steed\"]}}"),
        "summon skeleton_horse ~9 ~ ~4 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,5],SkeletonTrap:1b,SkeletonTrapTime:17990,Tags:[\"trap\"]}".to_owned(),
        "summon skeleton_horse ~9 ~ ~-4 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,6],SkeletonTrap:1b,SkeletonTrapTime:17998,PersistenceRequired:1b,Tags:[\"kept\"]}".to_owned(),
        "summon zombie_horse ~11 ~ ~ {NoAI:1b,Silent:1b,UUID:[I;7,9,1,7],Age:-24000,Tags:[\"foal\"]}".to_owned(),
        "summon donkey ~11 ~ ~3 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,8],Age:-24000,Tags:[\"colt\"]}".to_owned(),
        "summon zombie_horse ~11 ~ ~-4 {NoAI:1b,Silent:1b,UUID:[I;7,9,1,9],Tags:[\"jockey\"],Passengers:[{id:\"minecraft:zombie\",NoAI:1b,Silent:1b,UUID:[I;7,9,1,10]}]}".to_owned(),
    ]
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "undead-horses", graveyard)
}

fn graveyard(party: &mut Party<'_>) {
    alone(party);
    commands(party, SETUP, SETTLE);
    freeze(party);
    let mut horses = Vec::new();
    for summon in stable() {
        horses.extend(commands(party, &[summon.as_str(), SYNC_STEP], SETTLE));
    }
    commands(party, FIRST_STEP, SETTLE);
    party.step_for(OPERATOR, "offers the wild skeleton horse wheat", &[select(WHEAT), use_on(horses[0])], SETTLE);
    party.step_for(OPERATOR, "feeds the wild zombie horse a mushroom", &[select(MUSHROOM), use_on(horses[2])], SETTLE);
    party.step_for(OPERATOR, "offers it a stick", &[select(STICK), use_on(horses[2])], SETTLE);
    party.step_for(OPERATOR, "saddles the tame skeleton horse", &[select(SADDLE), use_on(horses[1])], SETTLE);
    party.step_for(OPERATOR, "mounts it", &[select(EMPTY), use_on(horses[1])], SETTLE);
    commands(party, DISMOUNT, SETTLE);
    party.step_for(OPERATOR, "armors the tame zombie horse", &[select(ARMOR), use_on(horses[3])], SETTLE);
    party.step_for(OPERATOR, "leashes the ridden zombie horse", &[select(LEAD), use_on(horses[8])], SETTLE);
    commands(party, FOAL_RIDES, SETTLE);
    commands(party, LATER_STEP, SETTLE);
    commands(party, LOOKS, SETTLE);
}

pub const GAZE: &str = "horse-gaze";

pub fn compare_gaze(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GAZE, peaceful_trap)
}

fn peaceful_trap(party: &mut Party<'_>) {
    alone(party);
    freeze(party);
    commands(party, &[
        "gamerule natural_health_regeneration false",
        "difficulty peaceful",
        "summon pig ~-3 ~ ~ {NoAI:1b,Passengers:[{id:'minecraft:zombie'},{id:'minecraft:chicken',NoAI:1b}]}",
        "execute if entity @e[type=zombie]",
        "execute if entity @e[type=chicken]",
        SYNC_STEP,
        "summon skeleton_horse ~2 ~ ~ {SkeletonTrap:1b,Tags:['peaceful_trap']}",
        "tick step 5",
        "data get entity @e[tag=peaceful_trap,limit=1] Rotation",
        "execute if entity @e[type=skeleton]",
        "data get entity @e[tag=peaceful_trap,limit=1] SkeletonTrap",
        "data get entity @e[tag=peaceful_trap,limit=1] Tame",
        "execute if entity @e[type=skeleton_horse]",
    ], SETTLE);
}
