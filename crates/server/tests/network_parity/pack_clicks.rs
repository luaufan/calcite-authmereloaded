use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::registry;
use calcite_protocol::play::{self, ClickInput, ContainerClick, InteractRequest};

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "pack-clicks";
const SETTLE: Duration = Duration::from_millis(1500);
const SETUP: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode survival",
    "clear",
    "item replace entity @s hotbar.0 with saddle",
    "item replace entity @s hotbar.1 with wheat 5",
    "item replace entity @s hotbar.2 with white_carpet",
    "item replace entity @s hotbar.3 with cobblestone 64",
    "item replace entity @s hotbar.4 with stick 64",
    "tick freeze",
];
const DONKEY: &str = r#"summon donkey 2.5 -60 0.5 {NoAI:1b,Silent:1b,Tame:1b,ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:apple",count:5}]}"#;
const LLAMA: &str = r#"summon llama 2.5 -60 3.5 {NoAI:1b,Silent:1b,Tame:1b,ChestedHorse:1b,Strength:2,Items:[{Slot:3b,id:"minecraft:apple",count:7}]}"#;
const DONKEY_CLICKS: &[(&str, i16)] = &[
    ("shift-clicks the saddle onto the donkey", 44),
    ("shift-clicks wheat into the donkey's chest", 45),
    ("shift-clicks the carpet, which the donkey can't wear", 46),
    ("shift-clicks cobblestone into the donkey's chest", 47),
    ("shift-clicks the saddle off", 0),
    ("shift-clicks the apples out of the chest", 2),
];
const LLAMA_CLICKS: &[(&str, i16)] = &[
    ("shift-clicks the carpet onto the llama", 37),
    ("shift-clicks sticks into the llama's chest", 39),
    ("shift-clicks cobblestone into the llama's chest", 38),
    ("shift-clicks the carpet off", 1),
    ("shift-clicks the apples out of the llama's chest", 3),
];
const LOOKS: &[&str] = &[
    r#"tellraw @s {"nbt":"Items","entity":"@e[type=donkey]"}"#,
    r#"tellraw @s {"nbt":"Items","entity":"@e[type=llama]"}"#,
    "data get entity @s Inventory",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, pack)])
}

fn summon(session: &mut Session, command: &str, kind: &str) -> i32 {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    let kind = registry("minecraft:entity_type").and_then(|types| types.id_of(kind)).expect("vanilla has pack animals") as i32;
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("the pack animal was summoned")
}

fn open(session: &mut Session, label: &str, entity: i32, container: i32) {
    let request = InteractRequest { entity, hand: 0, location: [0.0, 1.0, 0.0], secondary: true };
    session.step(label, &[play::interact(&request)], SETTLE);
    session.transcript.container = container;
}

fn shift_clicks(session: &mut Session, container: i32, clicks: &[(&str, i16)]) {
    for &(label, slot) in clicks {
        let state_id = session.transcript.state_id;
        let packet = play::container_click(&ContainerClick { container, state_id, slot, button: 0, input: ClickInput::QuickMove, changed: Vec::new(), carried: None });
        session.step(label, &[packet], SETTLE);
    }
    session.step("closes the pack", &[play::container_close(container)], SETTLE);
}

fn pack(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let donkey = summon(session, DONKEY, "minecraft:donkey");
    let llama = summon(session, LLAMA, "minecraft:llama");
    open(session, "sneaks on the donkey to open its pack", donkey, 1);
    shift_clicks(session, 1, DONKEY_CLICKS);
    open(session, "sneaks on the llama to open its pack", llama, 2);
    shift_clicks(session, 2, LLAMA_CLICKS);
    run(session, LOOKS);
}
