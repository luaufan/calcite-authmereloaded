use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::consuming::finishes;
use super::interaction::{MAIN_HAND, Sequence, select};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "food-odds";
const SETTLE: Duration = Duration::from_millis(1500);
const FACING: [f32; 2] = [0.0, 30.0];
const BITES: usize = 4;
const SETUP: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "gamemode creative",
    "tp @s 0.5 -60 0.5 0 30",
    "item replace entity @s hotbar.0 with rotten_flesh",
    "item replace entity @s hotbar.1 with chicken",
    "item replace entity @s hotbar.2 with poisonous_potato",
    "item replace entity @s hotbar.3 with pufferfish",
    "item replace entity @s hotbar.4 with spider_eye",
];
const FOODS: &[(i16, &str, usize)] = &[(0, "rotten flesh", BITES), (1, "raw chicken", BITES), (2, "a poisonous potato", BITES), (3, "a pufferfish", 1), (4, "a spider eye", 1)];
const DONE: &[&str] = &["clear @s", "gamemode survival"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, feast)])
}

fn command(session: &mut Session, command: &str) {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
}

fn feast(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for each in SETUP {
        command(session, each);
    }
    let mouth = Sequence::default();
    for &(slot, food, bites) in FOODS {
        session.step(&format!("takes {food}"), &[select(slot)], SETTLE);
        for _ in 0..bites {
            session.awaiting(&format!("eats {food}"), &[mouth.use_item(MAIN_HAND, FACING)], finishes, SETTLE);
            command(session, "effect clear @s");
        }
    }
    for each in DONE {
        command(session, each);
    }
}
