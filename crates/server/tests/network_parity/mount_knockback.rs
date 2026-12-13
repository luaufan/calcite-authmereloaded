use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::punch;
use super::spawned::type_id;

pub const GROUP: &str = "mount-knockback";
const VISITOR: &str = "Visitor";
const DYING: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "tp Visitor 0.5 -60 2.5",
    "item replace entity Visitor weapon.mainhand with carrot_on_a_stick",
    "tick freeze",
];
const BOAT: (&str, &str) = ("minecraft:oak_boat", "summon oak_boat 0.5 -60 2.5 {UUID:[I;9,41,1,1]}");
const PIG: (&str, &str) = (
    "minecraft:pig",
    "summon pig 0.5 -60 2.5 {UUID:[I;9,41,1,2],NoAI:1b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}}}",
);
const BOAT_READ: &[&str] = &[
    "data get entity @e[type=oak_boat,limit=1] Motion",
    "kill @e[type=oak_boat]",
    "kill @e[type=item]",
    "tp Visitor 0.5 -60 2.5",
];
const PIG_READ: &[&str] = &[
    "data get entity @e[type=pig,limit=1] Health",
    "data get entity @e[type=pig,limit=1] Motion",
    "gamerule mob_drops false",
    "kill @e[type=pig]",
    "gamerule mob_drops true",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, plot)
}

fn command(party: &mut Party, actor: &str, command: &str) {
    party.step(actor, &format!("/{command}"), &[play::chat_command(command)]);
}

fn last_spawned(party: &mut Party, kind: &str) -> i32 {
    let kind = type_id(kind);
    let spawned = &party.session(OPERATOR).transcript.spawned;
    spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("the mount was spawned")
}

fn punch_ridden(party: &mut Party, (kind, summon): (&str, &str)) {
    command(party, OPERATOR, summon);
    command(party, OPERATOR, &format!("ride Visitor mount @e[type={kind},limit=1]"));
    let mount = last_spawned(party, kind);
    party.step(OPERATOR, &format!("punches the ridden {kind}"), &[play::attack(mount), punch()]);
}

fn plot(party: &mut Party) {
    party.join(OPERATOR);
    party.join(VISITOR);
    for line in SETUP {
        command(party, OPERATOR, line);
    }
    punch_ridden(party, BOAT);
    for line in BOAT_READ {
        command(party, OPERATOR, line);
    }
    punch_ridden(party, PIG);
    for line in PIG_READ {
        command(party, OPERATOR, line);
    }
    party.step_for(OPERATOR, "lets the ridden pig finish dying", &[play::client_tick_end()], DYING);
    command(party, OPERATOR, "tp Visitor 0.5 -60 2.5");
    party.step_for(OPERATOR, "lets the visitor land", &[play::client_tick_end()], DYING);
}
