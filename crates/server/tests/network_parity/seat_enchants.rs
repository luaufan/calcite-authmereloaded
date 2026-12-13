use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "seat-enchants";
const LINES: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "time set 18000",
    "tp @s 8.5 -60 6.5 180 0",
    r#"summon oak_boat 0.5 -60 0.5 {Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["rower"],equipment:{feet:{id:"minecraft:leather_boots",count:1,components:{"minecraft:enchantments":{"seat:seated":1}}},legs:{id:"minecraft:leather_leggings",count:1,components:{"minecraft:enchantments":{"seat:beside":1}}},chest:{id:"minecraft:leather_chestplate",count:1,components:{"minecraft:enchantments":{"seat:upward":1}}}}},{id:"minecraft:skeleton",NoAI:1b,Silent:1b,PersistenceRequired:1b}]}"#,
    r#"summon pig 4.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["mount"],equipment:{feet:{id:"minecraft:leather_boots",count:1,components:{"minecraft:enchantments":{"seat:carrying":1}}},legs:{id:"minecraft:leather_leggings",count:1,components:{"minecraft:enchantments":{"seat:upward":1}}}},Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["jockey"],equipment:{feet:{id:"minecraft:leather_boots",count:1,components:{"minecraft:enchantments":{"seat:seated":1}}}}}]}"#,
    r#"summon oak_boat 8.5 -60 0.5 {Tags:["mine"]}"#,
    r#"item replace entity @s armor.feet with leather_boots[enchantments={"seat:seated":1}]"#,
    r#"item replace entity @s armor.legs with leather_leggings[enchantments={"seat:beside":1}]"#,
    "ride @s mount @e[type=oak_boat,tag=mine,limit=1]",
    "tick step 5",
    "execute if entity @e[tag=rower,tag=seated]",
    "execute if entity @e[tag=rower,tag=beside]",
    "execute if entity @e[tag=rower,tag=upward]",
    "execute if entity @e[tag=mount,tag=carrying]",
    "execute if entity @e[tag=mount,tag=upward]",
    "execute if entity @e[tag=jockey,tag=seated]",
    "execute if entity @s[tag=seated]",
    "execute if entity @s[tag=beside]",
    r#"summon oak_boat 12.5 -60 0.5 {Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["guard"],equipment:{chest:{id:"minecraft:leather_chestplate",count:1,components:{"minecraft:enchantments":{"seat:guarded":1}}}}}]}"#,
    r#"summon zombie 16.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["bare"],equipment:{chest:{id:"minecraft:leather_chestplate",count:1,components:{"minecraft:enchantments":{"seat:guarded":1}}}}}"#,
    "damage @e[tag=guard,limit=1] 8 minecraft:generic",
    "damage @e[tag=bare,limit=1] 8 minecraft:generic",
    "data get entity @e[tag=guard,limit=1] Health",
    "data get entity @e[tag=bare,limit=1] Health",
    "ride @s dismount",
    "item replace entity @s armor.feet with air",
    "item replace entity @s armor.legs with air",
    "tag @s remove seated",
    "kill @e[type=!player]",
    "tick step 25",
    "kill @e[type=item]",
    "tick unfreeze",
];

fn seats(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, seats)])
}
