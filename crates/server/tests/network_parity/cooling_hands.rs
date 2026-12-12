use std::net::SocketAddr;
use std::time::Duration;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::mobs::use_on;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "cooling-hands";
const SETTLE: Duration = Duration::from_millis(1500);
const AT_THE_WATER: [f32; 2] = [0.0, 41.0];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamemode survival",
    "tp @s 0.5 -60 0.5 0 0",
    "setblock 0 -61 2 water",
    "clear",
    r#"item replace entity @s hotbar.0 with bucket[use_cooldown={seconds:10,cooldown_group:"test:pail"}] 2"#,
    "summon cow 0.5 -60 -1.5 {NoAI:1b,UUID:[I;9,9,9,1]}",
    "summon interaction 1.5 -60 0.5 {UUID:[I;9,9,9,2],width:1f,height:1f}",
];
const LOOKS: &[&str] = &["data get entity @e[type=interaction,limit=1]", "data get entity @s Inventory", "gamemode creative"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, cooling)])
}

fn cooling(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let cow = last_spawned(session, "minecraft:cow");
    let box_id = last_spawned(session, "minecraft:interaction");
    let hand = Sequence::default();
    session.step("fills a bucket that cools its group", &[hand.use_item(MAIN_HAND, AT_THE_WATER)], SETTLE);
    session.step("milks the cow with a cooling bucket", &[use_on(cow)], SETTLE);
    session.step("uses the interaction with a cooling bucket", &[use_on(box_id)], SETTLE);
    run(session, LOOKS);
}
