use std::net::SocketAddr;

use super::combat::command;
use super::interaction::Sequence;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::WATCHER;

pub const GROUP: &str = "global-sounds";
const LAST_FRAME: [i32; 3] = [10, -60, 13];
const FRAMES: &[&str] = &[
    "fill 9 -60 9 11 -60 9 end_portal_frame[facing=south,eye=true]",
    "fill 9 -60 13 11 -60 13 end_portal_frame[facing=north,eye=true]",
    "fill 8 -60 10 8 -60 12 end_portal_frame[facing=east,eye=true]",
    "fill 12 -60 10 12 -60 12 end_portal_frame[facing=west,eye=true]",
    "setblock 10 -60 13 end_portal_frame[facing=north]",
    "item replace entity @s weapon.mainhand with ender_eye",
];
const SPOTS: &[&str] = &["gamerule random_tick_speed 0", "tp @s 10.5 -60 15.5 180 60", "tp Watcher 80.5 -60 15.5 90 0"];
const CLEARED: &[&str] = &["fill 8 -60 9 12 -60 13 air"];
const LOCAL: &str = "gamerule global_sound_events false";
const GLOBAL: &str = "gamerule global_sound_events true";

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, open_twice)
}

fn open_twice(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.confirm_teleports(OPERATOR);
    party.join(WATCHER);
    party.confirm_teleports(WATCHER);
    command(party, OPERATOR, SPOTS);
    let hand = Sequence::default();
    command(party, OPERATOR, FRAMES);
    party.step(OPERATOR, "opens a portal heard everywhere", &[hand.place_on_top(LAST_FRAME)]);
    command(party, OPERATOR, CLEARED);
    command(party, OPERATOR, &[LOCAL]);
    command(party, OPERATOR, FRAMES);
    party.step(OPERATOR, "opens a portal heard nearby", &[hand.place_on_top(LAST_FRAME)]);
    command(party, OPERATOR, CLEARED);
    command(party, OPERATOR, &[GLOBAL]);
    party.leave(WATCHER);
}
