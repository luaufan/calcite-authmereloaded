use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;

use super::commands::{command_in_phase, step_ticks_in_phase, synced_command};
use super::farm::{alone, commands, freeze};
use super::interaction::{MAIN_HAND, Sequence};
use super::mobs::use_on;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;

pub const GROUP: &str = "copper-golems";
pub const SPLIT_GROUP: &str = "copper-splits";

const SETTLE: Duration = Duration::from_millis(1500);
const DISPENSING: Duration = Duration::from_millis(2500);
const MIDDLE: [f32; 3] = [0.5, 0.5, 0.5];
const NAMED_STATUE: [i32; 3] = [-2, -60, 2];
const EXPOSED_STATUE: [i32; 3] = [-2, -60, -1];
const CARRYING_TICKS: u64 = 140;
const SPLIT_AFTER_TICKS: u64 = 40;

const PLACE: &[&str] = &["gamerule random_tick_speed 0", "gamerule mob_drops false", "tp @s 0.5 -60 0.5 -90 0"];
const GOLEMS: &[&str] = &[
    r#"summon copper_golem 2.5 -60 -1.5 {NoAI:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,1,1],Rotation:[0f,0f],weather_state:"exposed",next_weather_age:1000000L,Tags:["waxer"]}"#,
    r#"summon copper_golem 2.5 -60 0.5 {NoAI:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,1,2],Rotation:[0f,0f],weather_state:"oxidized",next_weather_age:1000000L,Tags:["scraped"]}"#,
    r#"summon copper_golem 2.5 -60 2.5 {NoAI:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,1,3],Rotation:[0f,0f],next_weather_age:1000000L,Tags:["fresh"]}"#,
    r#"summon copper_golem 0.5 -60 -2.5 {NoAI:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,1,4],Rotation:[0f,0f],next_weather_age:1000000L,Tags:["flowered"],equipment:{saddle:{id:"minecraft:poppy",count:1}}}"#,
    r#"summon copper_golem 0.5 -60 3.5 {NoAI:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,1,5],Rotation:[0f,0f],next_weather_age:1000000L,Tags:["holder"],equipment:{mainhand:{id:"minecraft:copper_ingot",count:3}}}"#,
];
const HONEYCOMB: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:honeycomb 2"];
const WAXED: &[&str] = &["data get entity @e[tag=waxer,limit=1] next_weather_age", "data get entity @s SelectedItem"];
const AXE: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:iron_axe"];
const SCRAPED: &[&str] = &[
    "data get entity @e[tag=waxer,limit=1] weather_state",
    "data get entity @e[tag=waxer,limit=1] next_weather_age",
    "data get entity @e[tag=scraped,limit=1] weather_state",
    "data get entity @e[tag=scraped,limit=1] next_weather_age",
    "data get entity @e[tag=fresh,limit=1] weather_state",
    "data get entity @s SelectedItem",
];
const SHEARS: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:shears"];
const SHORN: &[&str] = &[
    "data get entity @e[tag=flowered,limit=1] equipment",
    "execute if entity @e[type=item,nbt={Item:{id:\"minecraft:poppy\"}}]",
    "data get entity @s SelectedItem",
];
const EMPTY_HAND: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:air"];
const TAKEN: &[&str] = &[
    "data get entity @e[tag=holder,limit=1] equipment",
    "execute if entity @e[type=item,nbt={Item:{id:\"minecraft:copper_ingot\",count:3}}]",
    "kill @e[type=item]",
];
const STATUES: &[&str] = &[
    r#"setblock -2 -60 2 minecraft:copper_golem_statue[facing=east,copper_golem_pose=sitting]{components:{"minecraft:custom_name":"Bob"}}"#,
    "setblock -3 -60 2 minecraft:comparator[facing=east]",
    "setblock -2 -60 -1 minecraft:exposed_copper_golem_statue[facing=north]",
    "tick step 4",
    "execute if block -3 -60 2 minecraft:comparator[powered=true]",
    "item replace entity @s weapon.mainhand with minecraft:iron_axe",
];
const POLISHED: &[&str] = &["execute if block -2 -60 -1 minecraft:copper_golem_statue[facing=north,copper_golem_pose=standing]"];
const RELEASED: &[&str] = &[
    "execute if block -2 -60 2 minecraft:air",
    "execute as @e[type=copper_golem,name=Bob] run data merge entity @s {NoAI:1b,next_weather_age:-2L}",
    "data get entity @e[type=copper_golem,name=Bob,limit=1] Rotation",
    "data get entity @e[type=copper_golem,name=Bob,limit=1] Pos",
    "data get entity @e[type=copper_golem,name=Bob,limit=1] weather_state",
    "data get entity @s SelectedItem",
    "tick step 4",
    "execute if block -3 -60 2 minecraft:comparator[powered=false]",
];
const WORKSHOP: &[&str] = &[
    "setblock 8 -60 6 minecraft:weathered_copper",
    "setblock 8 -59 6 minecraft:carved_pumpkin[facing=west]",
    "setblock 11 -60 6 minecraft:waxed_exposed_copper",
    "setblock 11 -59 6 minecraft:jack_o_lantern[facing=north]",
    "setblock 14 -60 5 minecraft:copper_chest[facing=west]",
    "setblock 14 -60 6 minecraft:oxidized_copper",
    "setblock 14 -59 6 minecraft:carved_pumpkin[facing=west]",
    r#"execute positioned 8.5 -59 6.5 as @e[type=copper_golem,distance=..1] run data merge entity @s {NoAI:1b,next_weather_age:-2L,Rotation:[90f,0f],attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}]}"#,
    r#"execute positioned 11.5 -59 6.5 as @e[type=copper_golem,distance=..1] run data merge entity @s {NoAI:1b,next_weather_age:-2L,Rotation:[90f,0f],attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}]}"#,
    r#"execute positioned 14.5 -59 6.5 as @e[type=copper_golem,distance=..1] run data merge entity @s {NoAI:1b,next_weather_age:-2L,Rotation:[90f,0f],attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}]}"#,
];
const BUILT: &[&str] = &[
    "execute if block 8 -60 6 minecraft:weathered_copper_chest[facing=west,type=single]",
    "execute if block 11 -60 6 minecraft:waxed_exposed_copper_chest[facing=north,type=single]",
    "execute if block 14 -60 6 minecraft:copper_chest[facing=west,type=left]",
    "execute if block 14 -60 5 minecraft:copper_chest[facing=west,type=single]",
    "execute if block 8 -59 6 minecraft:air",
    "execute if block 11 -59 6 minecraft:air",
    r#"execute positioned 8.5 -58.95 6.5 if entity @e[type=copper_golem,distance=..0.001,nbt={weather_state:"weathered"}]"#,
    r#"execute positioned 11.5 -58.95 6.5 if entity @e[type=copper_golem,distance=..0.001,nbt={weather_state:"exposed"}]"#,
    r#"execute positioned 14.5 -58.95 6.5 if entity @e[type=copper_golem,distance=..0.001,nbt={weather_state:"oxidized"}]"#,
];
const DISPENSER: &[&str] = &[
    "fill 17 -59 6 19 -57 7 minecraft:glass hollow",
    "setblock 18 -59 6 minecraft:air",
    "setblock 18 -58 6 minecraft:air",
    "setblock 18 -60 6 minecraft:copper_block",
    "setblock 18 -59 5 minecraft:dispenser[facing=south]{Items:[{Slot:0b,id:\"minecraft:carved_pumpkin\",count:2}]}",
    "setblock 18 -58 5 minecraft:redstone_block",
    "tick step 4",
    r#"execute positioned 18.5 -59 6.5 as @e[type=copper_golem,distance=..1] run data merge entity @s {NoAI:1b,next_weather_age:-2L,Rotation:[90f,0f],attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}]}"#,
    "execute if block 18 -60 6 minecraft:copper_chest[facing=north,type=single]",
    "execute positioned 18.5 -58.95 6.5 if entity @e[type=copper_golem,distance=..0.2]",
    "data get block 18 -59 5 Items",
    "tp @e[type=copper_golem,x=18.5,y=-59,z=6.5,distance=..1] 18.5 -60 10.5",
    "setblock 18 -58 5 minecraft:air",
    "tick step 1",
    "setblock 18 -58 5 minecraft:redstone_block",
    "tick step 5",
    "data get block 18 -59 5 Items",
    "execute if block 18 -59 6 minecraft:air",
    "setblock 18 -58 5 minecraft:air",
];
const WEATHERING: &[&str] = &[
    "fill 6 -60 -6 12 -60 -6 minecraft:light",
    r#"summon copper_golem 6.5 -60 -5.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,3,1],Rotation:[0f,0f],next_weather_age:5L,Tags:["aging"]}"#,
    r#"summon copper_golem 8.5 -60 -5.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,3,2],Rotation:[0f,0f],weather_state:"weathered",next_weather_age:5L,Tags:["ripening"]}"#,
    r#"summon copper_golem 10.5 -60 -5.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,3,3],Rotation:[0f,0f],weather_state:"oxidized",next_weather_age:0L,Tags:["sheltered"]}"#,
    r#"summon copper_golem 12.5 -60 -5.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,3,4],Rotation:[0f,0f],weather_state:"exposed",next_weather_age:-2L,Tags:["sealed"]}"#,
    "tick step 3",
    "data get entity @e[tag=aging,limit=1] weather_state",
    "data get entity @e[tag=ripening,limit=1] weather_state",
    "data get entity @e[tag=ripening,limit=1] next_weather_age",
    "data get entity @e[tag=sheltered,limit=1] weather_state",
    "data get entity @e[tag=sheltered,limit=1] next_weather_age",
    "data get entity @e[tag=sealed,limit=1] weather_state",
    "data get entity @e[tag=sealed,limit=1] next_weather_age",
];
const CELL: &[&str] = &[
    "fill 61 -61 -1 65 -57 1 minecraft:glass hollow",
    "fill 62 -59 0 62 -58 0 minecraft:glass",
    "fill 64 -59 0 64 -58 0 minecraft:glass",
    r#"setblock 62 -60 0 minecraft:copper_chest[facing=east]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:10}]}"#,
    r#"setblock 64 -60 0 minecraft:chest[facing=west]{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:7L}"#,
];
const PORTER: &str = r#"summon copper_golem 63.5 -60 0.5 {UUID:[I;7,23,4,1],Rotation:[0f,0f],Brain:{memories:{}},Tags:["porter"]}"#;
const CARRIED: &[&str] = &[
    "execute as @e[tag=porter] run data merge entity @s {NoAI:1b,next_weather_age:-2L}",
    "data get block 62 -60 0 Items",
    "data get block 64 -60 0 Items",
    "data get entity @e[tag=porter,limit=1] equipment",
    "data get entity @e[tag=porter,limit=1] Pos",
];
const SPLIT_CELLS: &[&str] = &[
    "fill 95 -61 -1 101 -57 2 minecraft:glass hollow",
    r#"setblock 96 -60 0 minecraft:copper_chest[facing=east,type=left]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:10}]}"#,
    "setblock 96 -60 1 minecraft:copper_chest[facing=east,type=right]",
    "setblock 100 -60 0 minecraft:chest[facing=west]",
    "fill 95 -61 -65 101 -57 -62 minecraft:glass hollow",
    r#"setblock 96 -60 -64 minecraft:copper_chest[facing=east,type=left]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:10}]}"#,
    "setblock 96 -60 -63 minecraft:copper_chest[facing=east,type=right]",
    "setblock 100 -60 -64 minecraft:chest[facing=west]",
];
const SPLITTERS: &[&str] = &[
    r#"summon copper_golem 98.5 -60 0.5 {UUID:[I;7,23,6,1],Rotation:[0f,0f],Brain:{memories:{}},Tags:["blocked_porter"]}"#,
    r#"summon copper_golem 98.5 -60 -63.5 {UUID:[I;7,23,6,2],Rotation:[0f,0f],Brain:{memories:{}},Tags:["split_porter"]}"#,
];
const SPLITTING: &[&str] = &["setblock 96 -59 1 minecraft:stone", "setblock 96 -60 -63 minecraft:air"];
const SPLIT: &[&str] = &[
    "execute as @e[tag=blocked_porter] run data merge entity @s {NoAI:1b,next_weather_age:-2L}",
    "execute as @e[tag=split_porter] run data merge entity @s {NoAI:1b,next_weather_age:-2L}",
    "data get block 96 -60 0 Items",
    "data get block 100 -60 0 Items",
    "data get block 96 -60 -64 Items",
    "data get block 100 -60 -64 Items",
    "data get entity @e[tag=blocked_porter,limit=1] equipment",
    "data get entity @e[tag=split_porter,limit=1] equipment",
];
const STORM: &[&str] = &[
    "forceload add 192 0",
    "gamerule fire_spread_radius_around_player 0",
    "setblock 200 -60 0 minecraft:light",
    r#"summon copper_golem 200.5 -60 0.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,5,1],Rotation:[0f,0f],weather_state:"oxidized",next_weather_age:1000000L,Tags:["struck"]}"#,
    r#"summon copper_golem 200.5 -60 2.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,5,2],Rotation:[0f,0f],next_weather_age:1000000L,Tags:["calm"]}"#,
    "summon lightning_bolt 200.5 -60 1.5",
    "tick step 4",
    r#"execute if entity @e[tag=struck,nbt={weather_state:"weathered"}]"#,
    r#"execute if entity @e[tag=calm,nbt={weather_state:"unaffected"}]"#,
    "kill @e[type=lightning_bolt]",
    "kill @e[tag=struck]",
    "kill @e[tag=calm]",
];
const ODD: &[&str] = &[
    r#"summon copper_golem 200.5 -60 4.5 {NoAI:1b,Silent:1b,attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],UUID:[I;7,23,5,3],Rotation:[0f,0f],weather_state:"rusty",next_weather_age:"soon",Tags:["odd"]}"#,
    "data get entity @e[tag=odd,limit=1] weather_state",
    "data get entity @e[tag=odd,limit=1] next_weather_age",
    "kill @e[tag=odd]",
    "tick step 25",
    "forceload remove 192 0",
];
const CLEANUP: &[&str] = &[
    "kill @e[type=copper_golem]",
    "kill @e[type=item]",
    "tick unfreeze",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, workshop)
}

pub fn compare_splits(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), SPLIT_GROUP, splits)
}

fn splits(party: &mut Party<'_>) {
    alone(party);
    freeze(party);
    commands(party, PLACE, SETTLE);
    split_chests(party);
    commands(party, CLEANUP, SETTLE);
}

fn workshop(party: &mut Party<'_>) {
    alone(party);
    freeze(party);
    commands(party, PLACE, SETTLE);
    tend(party);
    statues(party);
    commands(party, WORKSHOP, SETTLE);
    commands(party, BUILT, SETTLE);
    commands(party, DISPENSER, DISPENSING);
    commands(party, WEATHERING, SETTLE);
    commands(party, CELL, SETTLE);
    let summoned = synced_command(party.session(OPERATOR), PORTER, SETTLE);
    step_ticks_in_phase(party.session(OPERATOR), summoned, CARRYING_TICKS);
    commands(party, CARRIED, SETTLE);
    commands(party, STORM, SETTLE);
    commands(party, ODD, SETTLE);
    commands(party, CLEANUP, SETTLE);
}

fn split_chests(party: &mut Party<'_>) {
    commands(party, SPLIT_CELLS, SETTLE);
    let session = party.session(OPERATOR);
    let summoned = synced_command(session, SPLITTERS[0], SETTLE);
    command_in_phase(session, summoned, SPLITTERS[1], SETTLE);
    step_ticks_in_phase(session, summoned, SPLIT_AFTER_TICKS);
    for command in SPLITTING {
        command_in_phase(session, summoned, command, SETTLE);
    }
    step_ticks_in_phase(session, summoned, CARRYING_TICKS);
    commands(party, SPLIT, SETTLE);
}

fn tend(party: &mut Party<'_>) {
    let golems = commands(party, GOLEMS, SETTLE);
    let [waxer, scraped, fresh, flowered, holder] = golems[..] else {
        panic!("five copper golems were summoned");
    };
    commands(party, HONEYCOMB, SETTLE);
    party.step_for(OPERATOR, "waxes the exposed golem", &[use_on(waxer)], SETTLE);
    party.step_for(OPERATOR, "waxes the waxed golem again", &[use_on(waxer)], SETTLE);
    commands(party, WAXED, SETTLE);
    commands(party, AXE, SETTLE);
    party.step_for(OPERATOR, "scrapes the wax off", &[use_on(waxer)], SETTLE);
    party.step_for(OPERATOR, "scrapes the exposed golem clean", &[use_on(waxer)], SETTLE);
    party.step_for(OPERATOR, "scrapes the clean golem", &[use_on(waxer)], SETTLE);
    party.step_for(OPERATOR, "scrapes the oxidized golem", &[use_on(scraped)], SETTLE);
    party.step_for(OPERATOR, "scrapes the fresh golem", &[use_on(fresh)], SETTLE);
    commands(party, SCRAPED, SETTLE);
    commands(party, SHEARS, SETTLE);
    party.step_for(OPERATOR, "shears the antenna flower", &[use_on(flowered)], SETTLE);
    party.step_for(OPERATOR, "shears the bare golem", &[use_on(fresh)], SETTLE);
    commands(party, SHORN, SETTLE);
    commands(party, EMPTY_HAND, SETTLE);
    party.step_for(OPERATOR, "takes the held ingots", &[use_on(holder)], SETTLE);
    party.step_for(OPERATOR, "reaches for an empty hand", &[use_on(fresh)], SETTLE);
    commands(party, TAKEN, SETTLE);
}

fn statues(party: &mut Party<'_>) {
    commands(party, STATUES, SETTLE);
    let operator = Sequence::default();
    party.step_for(OPERATOR, "scrapes the exposed statue", &[operator.click(MAIN_HAND, EXPOSED_STATUE, Direction::Up, MIDDLE)], SETTLE);
    commands(party, POLISHED, SETTLE);
    party.step_for(OPERATOR, "wakes the named statue", &[operator.click(MAIN_HAND, NAMED_STATUE, Direction::Up, MIDDLE)], SETTLE);
    commands(party, RELEASED, SETTLE);
}
