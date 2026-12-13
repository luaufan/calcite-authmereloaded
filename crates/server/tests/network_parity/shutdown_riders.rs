use std::net::SocketAddr;

use calcite_protocol::play;

use super::party::{Party, compare_parties};
use super::players::OPERATOR;

pub const GROUP: &str = "shutdown-riders";
const VISITOR: &str = "Visitor";
const OPERATOR_LINES: &[&str] = &[
    "op Visitor",
    "tp Visitor 0.5 -60 3.5",
    "summon oak_boat 0.5 -60 3.5 {Tags:[\"seat\"],UUID:[I;9,40,1,1]}",
    "ride Visitor mount @e[tag=seat,limit=1]",
    "summon oak_boat 4.5 -60 3.5 {Tags:[\"empty\"],UUID:[I;9,40,1,2]}",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, plot)
}

fn command(party: &mut Party, actor: &str, command: &str) {
    party.step(actor, &format!("/{command}"), &[play::chat_command(command)]);
}

fn plot(party: &mut Party) {
    party.join(OPERATOR);
    party.join(VISITOR);
    for line in OPERATOR_LINES {
        command(party, OPERATOR, line);
    }
    command(party, VISITOR, "stop");
}
