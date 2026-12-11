use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "hanging-hits";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule advance_time false",
    "time set 18000",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 5 -60 -8 5 -57 44 obsidian",
    "fill -4 -63 28 12 -61 44 obsidian",
    r#"summon item_frame 4 -59 -5 {Facing:4b,block_pos:[I;4,-59,-5],Item:{id:"minecraft:diamond",count:1}}"#,
    r#"summon painting 4 -59 -2 {facing:1b,block_pos:[I;4,-59,-2],variant:"minecraft:kebab"}"#,
    r#"summon painting 4 -59 1 {facing:1b,block_pos:[I;4,-59,1],variant:"minecraft:kebab"}"#,
    r#"summon painting 4 -59 4 {facing:1b,block_pos:[I;4,-59,4],variant:"minecraft:kebab"}"#,
    r#"summon item_frame 4 -59 14 {Facing:4b,block_pos:[I;4,-59,14],Item:{id:"minecraft:emerald",count:1}}"#,
    r#"summon painting 4 -59 16 {facing:1b,block_pos:[I;4,-59,16],variant:"minecraft:kebab"}"#,
    r#"summon item_frame 4 -59 24 {Facing:4b,block_pos:[I;4,-59,24]}"#,
    r#"summon painting 4 -59 26 {facing:1b,block_pos:[I;4,-59,26],variant:"minecraft:kebab"}"#,
    r#"summon item_frame 4 -59 34 {Facing:4b,block_pos:[I;4,-59,34],Item:{id:"minecraft:gold_ingot",count:1}}"#,
    r#"summon painting 4 -59 36 {facing:1b,block_pos:[I;4,-59,36],variant:"minecraft:kebab"}"#,
    r#"summon item_frame 4 -59 41 {Facing:4b,block_pos:[I;4,-59,41],Fixed:1b}"#,
    r#"summon item_frame 4 -59 43 {Facing:4b,block_pos:[I;4,-59,43],Invulnerable:1b}"#,
];
const SKELETON: &str = "summon skeleton 0.5 -60 8.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;1,2,3,4]}";
const HITS: &[(&str, &str)] = &[
    ("an arrow knocks the diamond out of a frame", "summon arrow 2.5 -58.5 -4.5 {Motion:[1.5d,0.0d,0.0d]}"),
    ("an arrow breaks the empty frame", "summon arrow 2.5 -58.5 -4.5 {Motion:[1.5d,0.0d,0.0d]}"),
    ("an arrow breaks a painting", "summon arrow 2.5 -58.5 -1.5 {Motion:[1.5d,0.0d,0.0d]}"),
    ("a skeleton's arrow hits a painting with mob griefing on", "summon arrow 2.5 -58.5 1.5 {Motion:[1.5d,0.0d,0.0d],Owner:[I;1,2,3,4]}"),
];
const GRIEFLESS: &[(&str, &str)] = &[
    ("a skeleton's arrow hits a painting without mob griefing", "summon arrow 2.5 -58.5 4.5 {Motion:[1.5d,0.0d,0.0d],Owner:[I;1,2,3,4]}"),
    ("a creeper blows up by a frame and a painting without mob griefing", "summon creeper 3.5 -60 15.5 {Fuse:0s,ignited:1b,NoAI:1b}"),
    ("a wind charge bursts by a frame and a painting", "summon wind_charge 3.5 -59 25.5 {Motion:[0.0d,0.0d,0.0d],acceleration_power:0.0d}"),
];
const BLASTS: &[(&str, &str)] = &[
    ("tnt blows up by a frame and a painting", "summon tnt 3.5 -60 35.5 {fuse:0s}"),
    ("an arrow hits a fixed frame", "summon arrow 2.5 -58.5 41.5 {Motion:[1.5d,0.0d,0.0d]}"),
    ("an arrow hits an invulnerable frame", "summon arrow 2.5 -58.5 43.5 {Motion:[1.5d,0.0d,0.0d]}"),
];
const LOOKS: &[&str] = &["execute if entity @e[type=item_frame]", "execute if entity @e[type=painting]", "execute if entity @e[type=item]"];
const CLEARED: &[&str] = &["kill @e[type=!player]", "gamerule mob_griefing true", "gamerule entity_drops true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hit)])
}

fn hit(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &[SKELETON]);
    shoot(session, HITS);
    run(session, LOOKS);
    run(session, &["gamerule mob_griefing false"]);
    shoot(session, GRIEFLESS);
    run(session, LOOKS);
    run(session, &["gamerule mob_griefing true", "gamerule entity_drops false"]);
    shoot(session, BLASTS);
    run(session, LOOKS);
    run(session, CLEARED);
    session.step("lets the bodies vanish", &[play::client_tick_end()], SETTLE);
}

fn shoot(session: &mut Session, shots: &[(&str, &str)]) {
    for (label, command) in shots {
        session.step(label, &[play::chat_command(command)], SETTLE);
    }
}
