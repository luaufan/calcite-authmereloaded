use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "slot-limits";
const HOTBAR: &str = r#"{type:"minecraft:slot_range",slots:"hotbar.*"}"#;
const DIAMONDS: &str = r#"{items:"minecraft:diamond"}"#;
const FILL: &[&str] = &[
    "clear",
    "item replace entity @s hotbar.0 with diamond",
    "item replace entity @s hotbar.1 with stick",
    "item replace entity @s hotbar.2 with diamond",
    "item replace entity @s hotbar.3 with diamond",
];

fn limited_then_filtered(limit: i32) -> String {
    format!(r#"{{type:"minecraft:filtered",item_filter:{DIAMONDS},slot_source:{{type:"minecraft:limit_slots",limit:{limit},slot_source:{HOTBAR}}}}}"#)
}

fn filtered_then_limited(limit: i32) -> String {
    format!(r#"{{type:"minecraft:limit_slots",limit:{limit},slot_source:{{type:"minecraft:filtered",item_filter:{DIAMONDS},slot_source:{HOTBAR}}}}}"#)
}

fn limits(session: &mut Session) {
    let lines = [
        format!(r#"item modify entity @s {} {{type:"minecraft:set_count",count:7}}"#, limited_then_filtered(2)),
        "data get entity @s Inventory".to_owned(),
        format!(r#"item modify entity @s {} {{type:"minecraft:set_count",count:5}}"#, filtered_then_limited(2)),
        "data get entity @s Inventory".to_owned(),
        format!("item replace entity @s {} with emerald 3", limited_then_filtered(3)),
        "data get entity @s Inventory".to_owned(),
        "item replace entity @s hotbar.0 with stick".to_owned(),
        format!("item replace entity @s {} with gold_ingot", limited_then_filtered(1)),
        format!(r#"item modify entity @s {} {{type:"minecraft:set_count",count:2}}"#, limited_then_filtered(1)),
        format!("item replace entity @s {} with gold_ingot", filtered_then_limited(1)),
        "data get entity @s Inventory".to_owned(),
        "clear".to_owned(),
    ];
    run(session, FILL);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    run(session, &lines);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, limits)])
}
