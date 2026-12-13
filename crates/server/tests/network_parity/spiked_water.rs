use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;

use super::commands::{run, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence, select};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "spiked-water";
const SETTLE: Duration = Duration::from_millis(1500);
const CAULDRON: [i32; 3] = [2, -60, 0];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const SPIKED: i16 = 0;
const EMPTY: i16 = 1;
const SPLASH_TICKS: u64 = 20;
const SPIKE: &str = r#"potion_contents={potion:"minecraft:water",custom_effects:[{id:"minecraft:speed",duration:200}]}"#;
const POUR: &str = "function spiked:pour";
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "clear",
    "setblock 2 -60 0 cauldron",
    "setblock 2 -61 3 dirt",
    "setblock 8 -60 0 campfire[lit=true]",
    "summon cow 8.5 -60 2.5 {NoAI:1b,UUID:[I;9,9,11,1]}",
    "summon snow_golem 6.5 -60 2.5 {NoAI:1b,UUID:[I;9,9,11,2]}",
    "summon axolotl 10.5 -60 2.5 {NoAI:1b,UUID:[I;9,9,11,3],Air:1000}",
    "tick freeze",
];
const LOOKS: &[&str] = &[
    "execute if block 2 -60 0 cauldron",
    "execute if block 2 -61 3 dirt",
    "data get block 2 -60 3 Items",
    "execute if block 8 -60 0 campfire[lit=true]",
    "data get entity 00000009-0000-0009-0000-000b00000001 active_effects",
    "data get entity 00000009-0000-0009-0000-000b00000002 Health",
    "data get entity 00000009-0000-0009-0000-000b00000003 Air",
    "kill @e[type=item]",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, spiked)])
}

fn spiked(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    run(session, &[&format!("item replace entity @s hotbar.0 with potion[{SPIKE}]")]);
    let hand = Sequence::default();
    session.step("pours spiked water into a cauldron", &[select(SPIKED), hand.click(MAIN_HAND, CAULDRON, Direction::Up, TOP)], SETTLE);
    session.step("stops drinking", &[select(EMPTY)], STEP);
    let poured = synced_command(session, POUR, SETTLE);
    step_ticks_in_phase(session, poured, SPLASH_TICKS);
    run(session, LOOKS);
}
