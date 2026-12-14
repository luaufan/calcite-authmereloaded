use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

const SETTLE: Duration = Duration::from_millis(1500);
const DRIFT: Duration = Duration::from_millis(2500);

const FUSES: &[&str] = &[
    "gamerule tnt_explodes false",
    "summon tnt ~2 ~3 ~",
    r#"summon tnt ~-2 ~ ~2 {fuse:20s,block_state:{id:"minecraft:tnt",properties:{unstable:"true"}}}"#,
    "summon tnt ~ ~1 ~-2 {fuse:0s,Motion:[0.0,0.5,0.0]}",
    r#"summon tnt ~ ~5 ~-3 {fuse:40s,NoGravity:1b,explosion_power:200f,owner:[I;1,2,3,4],block_state:"minecraft:stone"}"#,
    "gamerule tnt_explodes true",
];

const PORTALS: &[&str] = &[
    "fill 30 -61 10 70 -61 32 obsidian",
    "fill 39 -60 19 41 -58 21 obsidian",
    "setblock 40 -59 20 nether_portal[axis=x]",
    "fill 40 -59 21 40 -58 21 air",
    "fill 59 -60 19 61 -58 21 obsidian",
    "setblock 60 -59 20 nether_portal[axis=x]",
    "fill 60 -59 21 60 -58 21 air",
];
const PRIMING: &[&str] = &[
    r#"summon tnt 40.5 -59 25.5 {fuse:20s,Tags:["moved"]}"#,
    "tp @e[type=tnt,tag=moved,limit=1] 40.5 -59 21.5",
    "summon tnt 60.5 -59 21.5 {fuse:20s}",
];
const CURRENT: &[&str] = &[
    "gamerule tnt_explodes false",
    "fill 79 -61 8 93 -61 12 stone",
    "fill 80 -60 9 92 -60 11 stone",
    "fill 80 -60 10 92 -60 10 air",
    "setblock 80 -60 10 water",
];
const DRIFTING: &str = "summon tnt 81.5 -60 10.5 {fuse:40s}";
const STANDING: &[&str] = &["execute if block 40 -59 20 nether_portal", "execute if block 60 -59 20 nether_portal"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "tnt", &[(OPERATOR, prime)])
}

fn prime(session: &mut Session) {
    for command in PORTALS {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
    let packets: Vec<Vec<u8>> = PRIMING.iter().map(|line| play::chat_command(line)).collect();
    session.step("primes tnt beside two portals, one teleported", &packets, SETTLE);
    for command in STANDING.iter().chain(FUSES).chain(CURRENT) {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
    session.step("primes tnt in flowing water", &[play::chat_command(DRIFTING)], DRIFT);
    session.step("/gamerule tnt_explodes true", &[play::chat_command("gamerule tnt_explodes true")], SETTLE);
}
