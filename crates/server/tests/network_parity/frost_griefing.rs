use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "frost-griefing";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_griefing false",
    "tp @s 0.5 -60 -4.5 0 30",
    "fill 0 -61 0 8 -61 8 water",
    "fill 1 -61 1 7 -61 7 stone",
    r#"summon zombie 0.5 -60 -0.5 {NoAI:1b,UUID:[I;9,9,10,1],equipment:{head:{id:"minecraft:leather_helmet"},feet:{id:"minecraft:diamond_boots",components:{"minecraft:enchantments":{"minecraft:frost_walker":2}}}}}"#,
    "summon armor_stand 8.5 -60 -0.5 {UUID:[I;9,9,10,2],equipment:{feet:{id:\"minecraft:diamond_boots\",components:{\"minecraft:enchantments\":{\"minecraft:frost_walker\":2}}}}}",
    "tick freeze",
];
const WALKS: &[&[&str]] = &[
    &["tp 00000009-0000-0009-0000-000a00000001 0.5 -60 4.5", "tick step 3", "fill 0 -61 0 8 -61 8 water replace frosted_ice"],
    &["tp 00000009-0000-0009-0000-000a00000002 8.5 -60 4.5", "tick step 3", "fill 0 -61 0 8 -61 8 water replace frosted_ice"],
    &["gamerule mob_griefing true", "tp 00000009-0000-0009-0000-000a00000001 0.5 -60 6.5", "tick step 3", "fill 0 -61 0 8 -61 8 water replace frosted_ice"],
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, griefing)])
}

fn griefing(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for walk in WALKS {
        run(session, walk);
    }
}
