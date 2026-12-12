use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::registry;
use calcite_protocol::play::{self, InteractRequest};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "hero-trades";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &["tp @s 0.5 -60 0.5 -90 0", "clear", "item replace entity @s hotbar.0 with emerald 64", "effect clear @s"];
const FARMER: &str = r#"summon villager 2.5 -60 0.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],VillagerData:{type:"minecraft:plains",profession:"minecraft:farmer",level:1},Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:3},sell:{id:"minecraft:bread",count:6},maxUses:12,xp:2,rewardExp:0b,priceMultiplier:0.05f},{buy:{id:"minecraft:emerald",count:40},buyB:{id:"minecraft:emerald",count:5},sell:{id:"minecraft:cake",count:1},maxUses:12,xp:2,rewardExp:0b,priceMultiplier:0.2f},{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:apple",count:4},maxUses:12,xp:2,rewardExp:0b,priceMultiplier:0.05f}]}}"#;
const HEROES: [&str; 3] = ["effect give @s hero_of_the_village 60 0", "effect give @s hero_of_the_village 60 4", "effect give @s hero_of_the_village 60 9"];
const DONE: &[&str] = &["effect clear @s", "kill @e[type=villager]", "clear"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, trade_as_hero)])
}

fn summon(session: &mut Session, command: &str) -> i32 {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    let kind = registry("minecraft:entity_type").and_then(|types| types.id_of("minecraft:villager")).expect("vanilla has villagers") as i32;
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("a villager was summoned")
}

fn open_trades(session: &mut Session, label: &str, villager: i32) {
    let request = InteractRequest { entity: villager, hand: 0, location: [0.0, 1.0, 0.0], secondary: false };
    session.step(label, &[play::interact(&request)], STEP);
    let container = session.transcript.container;
    session.step("closes the trades", &[play::container_close(container)], STEP);
}

fn trade_as_hero(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let farmer = summon(session, FARMER);
    open_trades(session, "opens the trades as nobody", farmer);
    for hero in HEROES {
        run(session, &[hero]);
        open_trades(session, &format!("opens the trades after {hero}"), farmer);
    }
    run(session, DONE);
}
