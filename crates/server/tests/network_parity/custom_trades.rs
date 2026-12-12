use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::registry;
use calcite_protocol::play::{self, InteractRequest};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "custom-trades";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &["tp @s 0.5 -60 0.5 -90 0", "clear", "tick freeze"];
const ARMORERS: [&str; 3] = [
    r#"summon villager 2.5 -60 0.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],Tags:["fresh"],VillagerData:{type:"minecraft:plains",profession:"minecraft:armorer",level:1}}"#,
    r#"summon villager 2.5 -60 2.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],Tags:["fresh"],VillagerData:{type:"minecraft:desert",profession:"minecraft:armorer",level:1}}"#,
    r#"summon villager 2.5 -60 -1.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],Tags:["fresh"],VillagerData:{type:"minecraft:plains",profession:"minecraft:armorer",level:2}}"#,
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, trade)])
}

fn summon(session: &mut Session, command: &str) -> i32 {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    let kind = registry("minecraft:entity_type").and_then(|types| types.id_of("minecraft:villager")).expect("vanilla has villagers") as i32;
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("a villager was summoned")
}

fn trade(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    for armorer in ARMORERS {
        let villager = summon(session, armorer);
        let request = InteractRequest { entity: villager, hand: 0, location: [0.0, 1.0, 0.0], secondary: false };
        session.step("opens the armorer's custom trades", &[play::interact(&request)], STEP);
        let container = session.transcript.container;
        session.step("closes the trades", &[play::container_close(container)], STEP);
        run(session, &["data get entity @e[tag=fresh,limit=1] Offers", "tag @e[tag=fresh] remove fresh"]);
    }
}
