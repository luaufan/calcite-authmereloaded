use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::registry;
use calcite_protocol::play::{self, ClickInput, InteractRequest};

use super::clicks::{click, container_clicks};
use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "villager-trades";
const SETTLE: Duration = Duration::from_millis(1500);
const ENTITY_TYPES: &str = "minecraft:entity_type";
const SETUP: &[&str] = &["tp @s 0.5 -60 0.5 -90 0", "clear", "item replace entity @s inventory.0 with emerald 64"];
const FARMER: &str = r#"summon villager 2.5 -60 0.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],VillagerData:{type:"minecraft:plains",profession:"minecraft:farmer",level:1},Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:3},sell:{id:"minecraft:bread",count:6},maxUses:2,xp:12,rewardExp:0b,priceMultiplier:0.05f}]}}"#;
const WANDERER: &str = r#"summon wandering_trader 1.5 -60 2.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:stick",count:1},maxUses:3,rewardExp:0b}]}}"#;
const LOOKS: &[&str] = &["data get entity @e[type=villager,limit=1] Xp", "data get entity @e[type=villager,limit=1] VillagerData"];
const KILLED: &[&str] = &["advancement revoke @s everything", "kill @e[type=!player]"];
const CLEARED: &[&str] = &["clear"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, trade)])
}

fn trade(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, SETUP);
    let farmer = summon(session, FARMER, "minecraft:villager");
    buy(session, "buys bread from a farmer", farmer);
    run(session, LOOKS);
    let wanderer = summon(session, WANDERER, "minecraft:wandering_trader");
    buy(session, "buys a stick from a wandering trader", wanderer);
    run(session, KILLED);
    session.step("lets the bodies vanish", &[play::client_tick_end()], SETTLE);
    run(session, CLEARED);
}

fn summon(session: &mut Session, command: &str, kind: &str) -> i32 {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    let kind = registry(ENTITY_TYPES).and_then(|types| types.id_of(kind)).expect("vanilla has traders") as i32;
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("a trader was summoned")
}

fn buy(session: &mut Session, label: &'static str, trader: i32) {
    let request = InteractRequest { entity: trader, hand: 0, location: [0.0, 1.0, 0.0], secondary: false };
    session.step(&format!("opens: {label}"), &[play::interact(&request)], STEP);
    session.step(&format!("picks: {label}"), &[play::select_trade(0)], STEP);
    container_clicks(session, &[click(label, 2, 0, ClickInput::QuickMove, &[], "")]);
    let container = session.transcript.container;
    session.step(&format!("closes: {label}"), &[play::container_close(container)], STEP);
}
