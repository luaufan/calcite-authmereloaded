use std::net::SocketAddr;
use std::time::Duration;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "decay-rules";
const SETTLE: Duration = Duration::from_millis(1500);
const BLAST_TICKS: u64 = 2;
const SCENE: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "gamerule tnt_explosion_drop_decay false",
    "gamerule mob_explosion_drop_decay false",
    "gamerule block_explosion_drop_decay false",
    "tp @s 0.5 -60 0.5",
    "tick freeze",
];
const BLASTS: [(&str, &str, i32); 3] = [
    ("tnt", "{fuse:1s}", 0),
    ("creeper", "{Fuse:1s,ignited:1b,NoAI:1b,Silent:1b}", 20),
    ("end_crystal", "{ShowBottom:0b}", 40),
];
const CRYSTAL_HIT: &str = "damage @e[type=end_crystal,limit=1] 1";
const LOOKS: &[&str] = &[
    "execute store result score @s decay if entity @e[type=item]",
    "scoreboard players get @s decay",
    r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    r#"tellraw @s {"nbt":"Pos","entity":"@e[type=item]"}"#,
];
const DONE: &[&str] = &[
    "kill @e[type=item]",
    "tick unfreeze",
    "scoreboard objectives remove decay",
    "gamerule tnt_explosion_drop_decay true",
    "gamerule mob_explosion_drop_decay true",
    "gamerule block_explosion_drop_decay true",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, blow_up_without_decay)])
}

fn blow_up_without_decay(session: &mut Session) {
    run(session, SCENE);
    run(session, &["scoreboard objectives add decay dummy"]);
    for (kind, data, z) in BLASTS {
        let blocks = [
            format!("fill 10 -61 {} 14 -61 {} minecraft:dirt", z - 2, z + 2),
            format!("fill 11 -60 {} 13 -60 {} minecraft:oak_log", z - 1, z + 1),
            format!("setblock 12 -59 {z} minecraft:gravel"),
        ];
        run(session, &blocks.each_ref().map(String::as_str));
        let primed = synced_command(session, &format!("summon {kind} 12.5 -59 {}.5 {data}", z + 2), SETTLE);
        if kind == "end_crystal" {
            run(session, &[CRYSTAL_HIT]);
        }
        step_ticks_in_phase(session, primed, BLAST_TICKS);
        run(session, LOOKS);
        run(session, &["kill @e[type=item]"]);
    }
    run(session, DONE);
}
