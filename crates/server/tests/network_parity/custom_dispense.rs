use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "custom-dispense";
const SETTLE: Duration = Duration::from_millis(600);
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 14.5 -60 -6.5 0 0",
    "setblock 10 -61 0 water",
    "setblock 18 -61 0 copper_block",
    "setblock 22 -61 0 respawn_anchor",
];
const DISPENSERS: [(i32, &str); 6] = [
    (10, r#"{id:"minecraft:stick",count:2,components:{"minecraft:dispense_behavior":[{type:"minecraft:fill_bottle"},{type:"minecraft:drop_item"}]}}"#),
    (14, r#"{id:"minecraft:stick",count:2,components:{"minecraft:dispense_behavior":[{type:"minecraft:fill_bottle"},{type:"minecraft:drop_item"}]}}"#),
    (18, r#"{id:"minecraft:stick",count:1,components:{"minecraft:dispense_behavior":"minecraft:honeycomb"}}"#),
    (22, r#"{id:"minecraft:dirt",count:1,components:{"minecraft:dispense_behavior":"minecraft:glowstone"}}"#),
    (26, r#"{id:"minecraft:stick",count:1,components:{"minecraft:dispense_behavior":[]}}"#),
    (30, r#"{id:"minecraft:stick",count:1,components:{"minecraft:dispense_behavior":[{type:"minecraft:fill_bottle"}]}}"#),
];
const LOOKS: &[&str] = &[
    "data get block 10 -60 0 Items",
    "data get block 14 -60 0 Items",
    "data get block 18 -60 0 Items",
    "data get block 22 -60 0 Items",
    "data get block 26 -60 0 Items",
    "data get block 30 -60 0 Items",
    "execute if block 18 -61 0 waxed_copper_block",
    "execute if block 22 -61 0 respawn_anchor[charges=1]",
    "execute if entity @e[type=item]",
];
const DONE: &[&str] = &["kill @e[type=item]", "fill 10 -61 0 31 -59 0 air", "fill 10 -61 0 31 -61 0 grass_block"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, dispense)])
}

fn dispense(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, SETUP);
    for (x, item) in DISPENSERS {
        let place = format!("setblock {x} -60 0 dispenser[facing=down]{{Items:[{{Slot:0b,{}}}]}}", &item[1..item.len() - 1]);
        let power = format!("setblock {x} -59 0 redstone_block");
        run(session, &[place.as_str()]);
        session.step(&format!("/{power}"), &[play::chat_command(&power)], SETTLE);
    }
    run(session, LOOKS);
    run(session, DONE);
}
