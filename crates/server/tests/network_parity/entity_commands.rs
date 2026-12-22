use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::selectors::{CROWD, settle};

const TAGS: &[&str] = &[
    "tag @e[type=pig] add herd",
    "tag @e[type=pig] add herd",
    "tag @e[name=Alpha] list",
    "tag @e[type=!player] list",
    "tag @e[name=Alpha] remove herd",
    "tag @e[name=Alpha] remove herd",
    "tellraw @s {selector:\"@e[tag=herd]\"}",
    "data get entity @e[name=Alpha,limit=1]",
    "data get entity @e[type=item,limit=1] Item",
    "data get entity @e[type=falling_block,limit=1] BlockState",
    "data merge entity @e[name=Echo,limit=1] {CustomName:\"Foxtrot\",Glowing:1b,Silent:1b}",
    "data modify entity @e[type=item,limit=1] Item.count set value 5",
    "data remove entity @e[name=Foxtrot,limit=1] Tags",
    "data merge entity @s {Tags:[\"x\"]}",
    "data merge entity @e[name=Alpha,limit=1] {}",
    "execute store result entity @e[name=Alpha,limit=1] data.tags int 1 run tag @e[name=Alpha] list",
    "data get entity @e[name=Alpha,limit=1] data",
    "tellraw @s {selector:\"@e[type=!player]\"}",
    "tellraw @s {nbt:\"Item\",entity:\"@e[type=item]\"}",
    "team add red",
    "team modify red color red",
    "team join red @e[name=Foxtrot]",
    "tellraw @s {selector:\"@e[name=Foxtrot]\"}",
    "team leave @e[name=Foxtrot]",
    "tellraw @s {selector:\"@e[name=Foxtrot]\"}",
    "fetchprofile entity @s",
    "fetchprofile entity @e[name=Alpha,limit=1]",
    "fetchprofile entity @e[type=pig]",
    "data merge entity @e[name=Alpha,limit=1] {Tags:[\"t0\",\"t1\",\"t2\",\"t3\",\"t4\",\"t5\",\"t6\",\"t7\",\"t8\",\"t9\",\"t10\",\"t11\",\"t12\"]}",
    "tag @e[name=Alpha] remove t0",
    "tag @e[name=Alpha] remove t1",
    "tag @e[name=Alpha] remove t2",
    "data get entity @e[name=Alpha,limit=1] Tags",
];

const MOVES: &[&str] = &[
    "data merge entity @e[name=Delta,limit=1] {NoGravity:0b,OnGround:1b,Pos:[1.5d,-60.0d,6.5d]}",
    "tp @e[name=Delta] 1.5 -60 6.5",
    "tp @e[type=item] 0.5 -60 2.5",
    "tp @e[name=Alpha] ~1 ~ ~ 45 10",
    "tp @e[name=Foxtrot] @s",
    "tp @e[name=Bravo] 18.5 -60 2.5 facing 0 -60 0",
    "tp @e[name=Bravo] 17.5 -60 2.5 facing entity @s eyes",
    "tp @e[name=Delta] @e[name=Alpha,limit=1]",
    "tp @e[name=Alpha] 3.5 -60 0.5",
];

const TURNS: &[&str] = &[
    "rotate @e[name=Alpha] 90 0",
    "rotate @e[name=Alpha] ~10 ~5",
    "rotate @e[name=Foxtrot] facing 0 -60 0",
    "rotate @e[name=Foxtrot] facing entity @s",
];

const QUERIES: &[&str] = &[
    "data get entity @e[name=Alpha,limit=1] Rotation",
    "data get entity @e[name=Alpha,limit=1] Pos",
    "data get entity @e[name=Bravo,limit=1] Rotation",
    "data get entity @e[name=Foxtrot,limit=1] Pos",
    "data get entity @e[type=item,limit=1] Pos",
    "tp @e[type=item] 0 30000000 0",
    "execute as @e[type=pig] run say hi",
    "execute as @e[type=pig,sort=nearest,limit=1] at @s run tellraw @a {selector:\"@e[distance=..1]\"}",
    "execute at @e[name=Bravo] run tellraw @s {selector:\"@n[type=!pig]\"}",
    "execute positioned as @e[type=falling_block] run tellraw @s {selector:\"@e[distance=..1]\"}",
    "execute rotated as @e[name=Alpha] run tellraw @s {selector:\"@e[x_rotation=..90,limit=3]\"}",
    "execute facing entity @e[name=Bravo,limit=1] feet run tellraw @s {selector:\"@s\"}",
    "execute as @e[name=Alpha] run tellraw @a {selector:\"@s\"}",
    "execute as @e[type=item] run tag @s add carried",
    "execute if entity @e[tag=carried]",
];

const RIDES: &[&str] = &[
    "ride @e[type=item,limit=1] mount @e[name=Alpha,limit=1]",
    "ride @e[type=item,limit=1] mount @e[name=Alpha,limit=1]",
    "ride @e[name=Alpha,limit=1] mount @e[type=item,limit=1]",
    "ride @e[name=Bravo,limit=1] mount @s",
    "execute as @e[name=Alpha] on passengers run tellraw @a {selector:\"@s\"}",
    "execute as @e[type=item] on vehicle run tellraw @a {selector:\"@s\"}",
    "execute as @e[type=item] on controller run tellraw @a {selector:\"@s\"}",
    "execute as @e[type=item] on origin run tellraw @a {selector:\"@s\"}",
    "ride @e[type=item,limit=1] dismount",
    "ride @e[type=item,limit=1] dismount",
];

const LIVING: &[&str] = &[
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed get",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed base set 0.3",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed base get",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed modifier add test:fast 0.1 add_value",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed modifier value get test:fast",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed get 100",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed modifier remove test:fast",
    "attribute @e[name=Alpha,limit=1] minecraft:movement_speed base reset",
    "attribute @e[name=Alpha,limit=1] minecraft:flying_speed get",
    "attribute @e[type=item,limit=1] minecraft:max_health get",
    "swing @e[type=item]",
    "damage @e[name=Echo,limit=1] 1 minecraft:magic",
    "fill 7 -60 7 9 -58 9 glass",
    "fill 8 -60 8 8 -58 8 air",
];

const SPREADS: &[&str] = &[
    "spreadplayers 8 8 0 1 under -58 false @e[type=item]",
    "spreadplayers 8 8 0 1 under -58 true @e[type=item]",
];

const KILLS: &[&str] = &[
    "team add red",
    "scoreboard objectives add points dummy",
    "scoreboard players set @e[type=falling_block] points 3",
    "team join red @e[type=falling_block]",
    "kill @e[type=falling_block]",
    "scoreboard players list",
    "kill @e[type=experience_orb]",
    "tellraw @s {selector:\"@e[type=!pig]\"}",
];

const CARRIED: &[&str] = &[
    "tick freeze",
    r#"summon pig -6.5 -60 -6.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,1,1],CustomName:"Golf",Rotation:[30f,0f],Passengers:[{id:"minecraft:pig",NoAI:1b,Silent:1b,UUID:[I;0,0,1,2],CustomName:"Hotel",Rotation:[50f,10f],Passengers:[{id:"minecraft:item",UUID:[I;0,0,1,3],Item:{id:"minecraft:apple"},PickupDelay:32767s,Age:-32768s,Tags:["perched"]}]}]}"#,
    "tp @e[name=Golf] ~2 ~ ~-5 ~10 ~",
    "tp @e[name=Golf] 4.5 -60 -8.5 -45 0",
    "fill -9 -61 -12 -6 -61 -8 stone",
    r#"summon horse -6.5 -60 -10.5 {NoAI:1b,Silent:1b,Tame:1b,UUID:[I;0,0,1,4],CustomName:"India",Rotation:[0f,0f],equipment:{saddle:{id:"minecraft:saddle"}}}"#,
];

const CARRIED_QUERIES: &[&str] = &[
    "data get entity @e[name=Hotel,limit=1] Pos",
    "data get entity @e[name=Hotel,limit=1] Rotation",
    "data get entity @e[tag=perched,limit=1] Pos",
];

const CARRYING: &[&str] = &[
    "ride @s mount @e[name=Golf,limit=1]",
    "tp @e[name=Golf] ~1 ~ ~1",
    "ride @s dismount",
    "ride @s mount @e[name=India,limit=1]",
    "tp @e[name=India] ~-1 ~ ~2 ~20 ~",
    "ride @s dismount",
    "kill @e[tag=perched]",
    "tick unfreeze",
];

const TAKEN: &[&str] = &[
    "tp @s 0.5 -60 0.5",
    r#"summon item 0.5 -60 -3.5 {Item:{id:"minecraft:stick"},PickupDelay:0s,UUID:[I;0,0,1,5],Tags:["taken"]}"#,
    "scoreboard players set @e[tag=taken] points 7",
    "team join red @e[tag=taken]",
    "tp @e[tag=taken] @s",
    "scoreboard players list",
    "team list red",
];

const OWNED: &[&str] = &[
    "tick freeze",
    r#"summon armor_stand 10.5 -60 -10.5 {NoGravity:1b,UUID:[I;0,0,2,1],CustomName:"Juliet"}"#,
    r#"summon marker 10.5 -60 -12.5 {UUID:[I;0,0,2,2],CustomName:"Kilo"}"#,
    r#"summon wolf 11.5 -60 -10.5 {NoAI:1b,Silent:1b,Owner:[I;0,0,2,1],CustomName:"Lima",Tags:["owned"]}"#,
    r#"summon wolf 11.5 -60 -12.5 {NoAI:1b,Silent:1b,Owner:[I;0,0,2,2],CustomName:"Mike",Tags:["owned"]}"#,
    r#"summon llama 12.5 -60 -10.5 {NoAI:1b,Silent:1b,Tame:1b,Variant:0,Strength:3,Owner:[I;0,0,2,1],CustomName:"November",Tags:["owned"]}"#,
    r#"summon vex 13.5 -58 -10.5 {NoAI:1b,Silent:1b,owner:[I;0,0,2,1],CustomName:"Oscar",Tags:["owned"]}"#,
    r#"summon tnt 14.5 -60 -10.5 {fuse:32767s,owner:[I;0,0,2,1],CustomName:"Papa",Tags:["owned"]}"#,
    r#"summon tnt 14.5 -60 -12.5 {fuse:32767s,owner:[I;0,0,2,2],CustomName:"Quebec",Tags:["owned"]}"#,
    r#"summon arrow 15.5 -60 -10.5 {NoGravity:1b,Owner:[I;0,0,2,2],CustomName:"Romeo",Tags:["owned"]}"#,
    r#"summon item 15.5 -60 -12.5 {Item:{id:"minecraft:apple"},PickupDelay:32767s,Age:-32768s,Thrower:[I;0,0,2,2],CustomName:"Sierra",Tags:["owned"]}"#,
    r#"summon area_effect_cloud 16.5 -60 -10.5 {Duration:32767,Owner:[I;0,0,2,1],CustomName:"Tango",Tags:["owned"]}"#,
    r#"summon evoker_fangs 16.5 -60 -12.5 {Warmup:32767,Owner:[I;0,0,2,1],CustomName:"Uniform",Tags:["owned"]}"#,
];

const OWNED_QUERIES: &[&str] = &[
    r#"execute as @e[tag=owned] on owner run tellraw @a {selector:"@s"}"#,
    r#"execute as @e[tag=owned] on origin run tellraw @a {selector:"@s"}"#,
    r#"execute as @e[name=Lima] on attacker run tellraw @a {selector:"@s"}"#,
    "damage @e[name=Lima,limit=1] 1 minecraft:mob_attack by @e[name=Juliet,limit=1]",
    r#"execute as @e[name=Lima] on attacker run tellraw @a {selector:"@s"}"#,
    r#"execute on attacker run tellraw @a {selector:"@s"}"#,
    r#"execute on vehicle run tellraw @a {selector:"@s"}"#,
];

const OWNED_RIDE: &[&str] = &[
    "ride @s mount @e[name=India,limit=1]",
    r#"execute on vehicle run tellraw @a {selector:"@s"}"#,
    r#"execute on owner run tellraw @a {selector:"@s"}"#,
    "ride @s dismount",
    "gamerule mob_drops false",
    "kill @e[tag=owned]",
    "kill @e[name=Juliet]",
    "kill @e[name=Kilo]",
    "tick unfreeze",
    "gamerule mob_drops true",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "entity-commands", &[(OPERATOR, command)])
}

pub fn compare_living(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "entity-living", &[(OPERATOR, living)])
}

fn command(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    settle(session, CROWD);
    run(session, TAGS);
    settle(session, MOVES);
    run(session, TURNS);
    run(session, QUERIES);
}

fn living(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    settle(session, CROWD);
    settle(session, RIDES);
    run(session, LIVING);
    settle(session, SPREADS);
    run(session, KILLS);
    settle(session, CARRIED);
    run(session, CARRIED_QUERIES);
    settle(session, CARRYING);
    settle(session, TAKEN);
    settle(session, OWNED);
    run(session, OWNED_QUERIES);
    settle(session, OWNED_RIDE);
}
