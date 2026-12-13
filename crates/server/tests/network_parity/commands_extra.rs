use std::net::SocketAddr;

use super::commands::{run, suggest};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "commands-extra";

const CONDITIONS: &[&str] = &[
    "clear",
    "give @s diamond 3",
    "item replace entity @s hotbar.2 with stone 7",
    "execute if items entity @s hotbar.* diamond",
    "execute if items entity @s hotbar.* *",
    "execute unless items entity @s hotbar.* diamond",
    "execute unless items entity @s weapon.offhand *",
    "execute if items entity @s container.* #minecraft:logs",
    "execute if slots entity @s hotbar.*",
    "execute unless slots entity @s weapon.mainhand",
    "execute if slots entity @s armor.*",
    "execute if items entity @s nope.* diamond",
    "setblock ~ ~ ~2 chest{Items:[{Slot:0b,id:\"stone\",count:5},{Slot:4b,id:\"dirt\",count:2}]}",
    "execute if items block ~ ~ ~2 container.* stone",
    "execute if items block ~ ~ ~2 container.* *",
    "execute unless items block ~ ~ ~2 container.0 dirt",
    "execute if items block ~ ~ ~2 container.30 *",
    "execute if slots block ~ ~ ~2 container.*",
    "execute unless slots block ~ ~ ~2 container.40",
    "execute if items block ~ ~-1 ~ container.* *",
    "execute if slots block ~ ~-1 ~ container.*",
    "execute if items block ~ ~ ~2 container.* stone run say found",
    "execute unless items block ~ ~ ~2 container.* stone run say missing",
    "execute if biome ~ ~ ~ plains",
    "execute if biome ~ ~ ~ #minecraft:is_overworld",
    "execute unless biome ~ ~ ~ desert",
    "execute if biome ~ ~ ~ desert",
    "execute if biome ~ ~ ~ nope",
    "execute if biome 100000 0 0 plains",
    "execute if biome ~ ~ ~ plains run say plains",
];
const SUMMONS: &[&str] = &[
    "execute summon armor_stand run execute if entity @s[type=armor_stand]",
    "execute summon armor_stand at @s run execute if entity @e[type=armor_stand,distance=..0.1]",
    "execute if entity @e[type=armor_stand]",
    "execute summon nope run say no",
    "execute summon player run say no",
    "kill @e[type=armor_stand]",
    "summon marker ~ ~1 ~ {Tags:[\"m\"],data:{a:1b},UUID:[I;5,6,7,8]}",
    "execute summon marker run execute if entity @s[type=marker]",
    "data get entity @e[type=marker,tag=m,limit=1] data",
    "execute if entity @e[type=marker]",
    "summon armor_stand ~ ~ ~ {Tags:[\"s\"],UUID:[I;9,10,11,12]}",
    "ride @e[tag=s,limit=1] mount @e[tag=m,limit=1]",
    "damage @e[tag=m,limit=1] 5",
    "tp @e[type=marker] ~ ~3 ~",
    "summon pig ~ ~ ~3 {NoAI:1b,Silent:1b,UUID:[I;2,2,2,2]}",
    "summon oak_boat ~1 ~ ~3 {Tags:[\"b\"],leash:{UUID:[I;2,2,2,2]}}",
    "summon minecart ~2 ~ ~3 {Tags:[\"c\"]}",
    "ride @e[tag=b,limit=1] mount @e[tag=c,limit=1]",
    "data get entity @e[tag=b,limit=1] leash",
    "kill @e[type=!player]",
    "summon marker ~2 ~ ~2 {UUID:[I;1,2,3,4],data:{kept:1b}}",
    "data get entity 00000001-0000-0002-0000-000300000004",
];
const POST_EFFECTS: &[&str] = &[
    "posteffect list @s",
    "posteffect add @s minecraft:creeper",
    "posteffect add @s creeper",
    "posteffect add @a spider",
    "posteffect list @s",
    "posteffect remove @s minecraft:invert",
    "posteffect remove @s creeper",
    "posteffect list @s",
    "posteffect clear @s",
    "posteffect clear @s",
    "posteffect list @s",
    "posteffect add @s nope:thing",
    "posteffect add @s Bad",
    "posteffect list @e",
    "posteffect add Nobody creeper",
];
const SETUP: &[&str] = &["attribute @s minecraft:scale modifier add test:big 0.5 add_value"];
const SUGGESTIONS: &[&str] = &[
    "/summon ",
    "/summon minecraft:pi",
    "/summon arm",
    "/execute summon ",
    "/execute summon minecraft:m",
    "/posteffect add @s ",
    "/posteffect ",
    "/attribute @s minecraft:scale modifier value get ",
    "/debug function ",
    "/execute if items entity @s ",
    "/execute if biome ~ ~ ~ ",
    "/execute if slots block ~ ~ ~ ",
    "/waypoint modify @s color hex ",
    "/waypoint modify @s color hex f",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, extra)])
}

fn extra(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, CONDITIONS);
    run(session, SUMMONS);
    run(session, POST_EFFECTS);
    run(session, SETUP);
    suggest(session, SUGGESTIONS);
    run(session, &["posteffect add @s minecraft:spider"]);
}
