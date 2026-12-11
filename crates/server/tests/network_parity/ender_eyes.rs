use std::net::SocketAddr;

use calcite_protocol::play::ItemAction;

use super::commands::run;
use super::explorer_maps;
use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::pair::Pair;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::stepping::synced_step;
use super::waits::STEP;

pub const GROUP: &str = "ender-eyes";
const EYE_LOOK: [f32; 2] = [-90.0, -30.0];
const SETUP: &[&str] = &[
    "gamemode creative",
    "clear",
    "fill 135 199 -58 139 199 -54 stone",
    "fill 119 199 -72 121 199 -70 stone",
    "tp @s 136.5 200 -55.5 -90 0",
    "scoreboard objectives add eyes minecraft.used:minecraft.ender_eye",
    "item replace entity @s hotbar.0 with ender_eye 2",
    "locate structure #minecraft:eye_of_ender_located",
];
const SURVIVAL: &[&str] = &["kill @e[type=eye_of_ender]", "advancement revoke @s everything", "gamemode survival", "tp @s 120.5 200 -70.5 -90 0"];
const LOOKS: &[&str] = &["kill @e[type=eye_of_ender]", "scoreboard players get @s eyes", "data get entity @s SelectedItem"];
const CLEARED: &[&str] = &["advancement revoke @s everything", "scoreboard objectives remove eyes", "gamemode creative", "clear"];

pub fn set_up(pair: &mut Pair) {
    explorer_maps::set_up(pair);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, throw_eyes)])
}

fn throw_eyes(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    throw(session, "throws an eye in creative");
    run(session, SURVIVAL);
    throw(session, "throws an eye in survival");
    run(session, LOOKS);
    run(session, CLEARED);
}

fn throw(session: &mut Session, label: &str) {
    let hand = Sequence::default();
    synced_step(session, label, &[hand.use_item(MAIN_HAND, EYE_LOOK)], STEP);
    session.step(&format!("stops: {label}"), &[single(ItemAction::ReleaseUseItem)], STEP);
}
