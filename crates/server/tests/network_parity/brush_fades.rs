use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::ItemAction;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "brush-fades";
const SAND: [i32; 3] = [0, -61, 0];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const BRUSH_STROKE: Duration = Duration::from_millis(500);
const FADING: Duration = Duration::from_millis(3000);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "setworldspawn 0 -60 0",
    r#"setblock 0 -61 0 suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:7L}"#,
    "item replace entity @s hotbar.0 with brush",
    "tp @s 0.5 -60 0.5 0 90",
];
const LOOKS: &[&str] = &["data get block 0 -61 0", "execute if block 0 -61 0 suspicious_sand[dusted=0]"];
const DONE: &[&str] = &["setblock 0 -61 0 grass_block", "item replace entity @s hotbar.0 with air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, fade)])
}

fn fade(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let hand = Sequence::default();
    session.step("brushes the sand once", &[hand.click(MAIN_HAND, SAND, Direction::Up, TOP)], BRUSH_STROKE);
    session.step("stops brushing", &[single(ItemAction::ReleaseUseItem)], FADING);
    run(session, LOOKS);
    run(session, DONE);
}
