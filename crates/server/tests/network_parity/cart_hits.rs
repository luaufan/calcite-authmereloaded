use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "cart-hits";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule advance_time false",
    "time set 18000",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill -2 -61 -4 30 -61 8 obsidian",
    "setblock 10 -61 0 redstone_block",
    "setblock 10 -60 0 activator_rail",
    "setblock 16 -61 4 sand",
    "setblock 16 -60 4 cactus",
    "gamerule tnt_explodes false",
];
const SHOTS: &[(&str, &str)] = &[
    ("a flaming arrow hits a minecart", "summon arrow 3.5 -59.7 0.5 {Motion:[1.5d,0.0d,0.0d],Fire:100s}"),
    ("a second arrow breaks the minecart", "summon arrow 3.5 -59.7 0.5 {Motion:[1.5d,0.0d,0.0d]}"),
    ("a tnt minecart rolls onto a powered activator rail while tnt can't explode", "summon tnt_minecart 10.5 -60 0.5"),
    ("a minecart slides into a cactus", "summon minecart 14.5 -60 4.5 {Motion:[0.6d,0.0d,0.0d]}"),
    ("an arrow hits an end crystal", "summon arrow 19.5 -59.5 0.5 {Motion:[1.5d,0.0d,0.0d]}"),
];
const TARGETS: &[&str] = &["summon minecart 6.5 -60 0.5", "summon end_crystal 22.5 -60 0.5 {ShowBottom:0b}"];
const LOOKS: &[&str] = &[
    "data get entity @e[type=tnt_minecart,limit=1] fuse",
    "execute if entity @e[type=minecart]",
    "execute if entity @e[type=end_crystal]",
    "execute if entity @e[type=item]",
];
const CLEARED: &[&str] = &["kill @e[type=!player]", "gamerule tnt_explodes true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, hit)])
}

fn hit(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, TARGETS);
    for (label, command) in SHOTS {
        session.step(label, &[play::chat_command(command)], SETTLE);
    }
    run(session, LOOKS);
    run(session, CLEARED);
    session.step("lets the drops settle", &[play::client_tick_end()], SETTLE);
}
