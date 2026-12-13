use std::net::SocketAddr;

use calcite_protocol::play::{self, JigsawGenerate};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "missing-pools";
const SETUP: &[&str] = &[
    "gamemode creative",
    r#"setblock 2 -60 0 jigsaw[orientation=north_up]{pool:"minecraft:nowhere",target:"minecraft:bottom",name:"minecraft:top",final_state:"minecraft:air",joint:"rollable"}"#,
];
const LOOKS: &[&str] = &["data get block 2 -60 0 pool", "setblock 2 -60 0 air"];

fn generating(session: &mut Session) {
    run(session, SETUP);
    let generate = JigsawGenerate { pos: [2, -60, 0], levels: 3, keep_jigsaws: false };
    session.step("generates from a jigsaw whose pool does not exist", &[play::jigsaw_generate(&generate)], STEP);
    run(session, LOOKS);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, generating)])
}
