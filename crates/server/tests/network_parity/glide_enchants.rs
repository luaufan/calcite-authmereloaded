use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "glide-enchants";
const LINES: &[&str] = &[
    "tick freeze",
    "gamerule random_tick_speed 0",
    "time set 18000",
    "tp @s 0.5 -60 12.5 180 0",
    r#"summon zombie 0.5 -40 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,FallFlying:1b,UUID:[I;7,46,1,1],Tags:["glider"],equipment:{chest:{id:"minecraft:elytra",count:1},feet:{id:"minecraft:leather_boots",count:1,components:{"minecraft:enchantments":{"glide:marker":1}}}}}"#,
    r#"summon zombie 4.5 -40 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;7,46,1,2],Tags:["walker"],equipment:{feet:{id:"minecraft:leather_boots",count:1,components:{"minecraft:enchantments":{"glide:marker":1}}}}}"#,
    "tick step 20",
    "execute if entity @e[tag=glider,tag=glided]",
    "execute if entity @e[tag=walker,tag=glided]",
    "kill @e[type=zombie]",
    "tick unfreeze",
];

fn gliding(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, gliding)])
}
