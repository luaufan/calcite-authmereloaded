use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, ItemAction};

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

const SIDE: f32 = 0.5;
const SETTLING: Duration = Duration::from_secs(3);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "setblock 4 -60 6 stone",
    "setblock 9 -60 6 sculk_sensor",
    "setblock 10 -60 6 redstone_lamp",
    "setblock 9 -60 8 comparator[facing=north]",
    "setblock 9 -60 9 redstone_lamp",
    "setblock 9 -59 6 amethyst_block",
    "setblock 4 -60 12 calibrated_sculk_sensor[facing=north]",
    "setblock 4 -60 13 redstone_block",
    "item replace entity @s weapon.mainhand with stone 64",
    "tp @s 4.5 -60 3.5",
];
const DESTROY: &[&str] = &["setblock 6 -60 4 stone", "setblock 6 -60 4 air destroy"];
const CALIBRATION_OFF: &[&str] = &["setblock 4 -60 13 air"];
const WOOL: &[&str] = &["fill 7 -61 0 7 -55 12 white_wool"];
const UNWOOL: &[&str] = &["fill 7 -61 0 7 -55 12 air", "item replace entity @s weapon.mainhand with spyglass"];
const FACING: [f32; 2] = [0.0, 10.0];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "sculk", &[(OPERATOR, listen)])
}

fn listen(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    let operator = Sequence::default();
    let against = [4, -60, 6];
    run(session, SETUP);
    session.listen("the sensors settle", SETTLING);
    session.step("places a block the sensor hears", &[operator.place_beside(against, Direction::North, SIDE)], STEP);
    session.listen("the vibration travels, the sensor clicks, powers and cools down", SETTLING);
    run(session, DESTROY);
    session.listen("a destroyed block is heard without a source", SETTLING);
    run(session, CALIBRATION_OFF);
    session.step("the calibrated sensor hears any frequency", &[operator.place_beside(against, Direction::South, SIDE)], STEP);
    session.listen("both sensors activate", SETTLING);
    run(session, WOOL);
    session.listen("the wool settles", SETTLING);
    session.step("wool occludes the vibration", &[operator.place_beside(against, Direction::West, SIDE)], STEP);
    session.listen("only the calibrated sensor hears it", SETTLING);
    run(session, UNWOOL);
    session.listen("the wool is gone", SETTLING);
    session.step("sneaks", &[play::player_input(true), play::client_tick_end()], STEP);
    session.step("looks through a spyglass while sneaking", &[operator.use_item(MAIN_HAND, FACING)], STEP);
    session.step("lowers the spyglass while sneaking", &[single(ItemAction::ReleaseUseItem)], STEP);
    session.step("stands up", &[play::player_input(false), play::client_tick_end()], STEP);
    session.step("looks through the spyglass standing", &[operator.use_item(MAIN_HAND, FACING)], STEP);
    session.listen("the sensors hear only the standing use", SETTLING);
}
