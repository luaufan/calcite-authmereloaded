use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "portal-spawns";

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule mob_drops false",
    "gamerule spawn_patrols false",
    "gamerule spawn_wandering_traders false",
    "difficulty hard",
    "time set noon",
    "tp @s 0.5 -60 0.5 0 0",
    "tick freeze",
    "forceload add 64 0 95 15",
];
const PORTAL: &[&str] = &[
    "fill 63 -61 8 85 -39 8 minecraft:obsidian",
    "fill 64 -60 8 84 -40 8 minecraft:air",
    "fill 64 -60 8 84 -40 8 minecraft:nether_portal[axis=x]",
    "fill 64 -60 7 84 -58 7 minecraft:glass",
    "fill 64 -60 9 84 -58 9 minecraft:glass",
];
const HERD: &str = "summon pig 90.5 -60 2.5 {NoAI:1b,Silent:1b}";
const HERD_SIZE: usize = 10;
const SPAWNING: &[&str] = &["gamerule spawn_mobs true", "gamerule random_tick_speed 4096"];
const SPAWN_TICKS: u64 = 40;
const STOPPED: &[&str] = &["gamerule random_tick_speed 0", "gamerule spawn_mobs false"];
const SPAWNED: &[&str] = &[
    "execute if entity @e[type=zombified_piglin,limit=1]",
    "execute if entity @e[type=zombified_piglin,limit=1,x=64,y=-60,z=8,dx=20,dy=0,dz=0]",
    "execute if entity @e[type=zombified_piglin,x=0,y=-64,z=0,dx=63,dy=200,dz=63]",
    "execute if entity @e[type=zombified_piglin,limit=1,nbt={PortalCooldown:300}]",
];
const CLEARED: &[&str] = &[
    "gamerule send_command_feedback false",
    "gamerule log_admin_commands false",
    "kill @e[type=zombified_piglin]",
    "execute as @e[type=chicken] run kill @s",
    "gamerule log_admin_commands true",
    "gamerule send_command_feedback true",
    "kill @e[type=pig]",
];
const DYING_TICKS: u64 = 25;
const UNFORCED: &[&str] = &["forceload remove 64 0 95 15"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, spawn)])
}

fn spawn(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, FIELD);
    run(session, PORTAL);
    for _ in 0..HERD_SIZE {
        run(session, &[HERD]);
    }
    run(session, SPAWNING);
    step_ticks_at_once(session, SPAWN_TICKS);
    run(session, STOPPED);
    run(session, SPAWNED);
    run(session, CLEARED);
    step_ticks_at_once(session, DYING_TICKS);
    run(session, UNFORCED);
}
