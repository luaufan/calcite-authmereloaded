use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "loot-limits";
const LINES: &[&str] = &[
    "clear",
    "item replace entity @s hotbar.0 with diamond",
    "item replace entity @s hotbar.1 with diamond 9",
    "item replace entity @s hotbar.2 with diamond 3",
    r#"item modify entity @s hotbar.0 {type:"minecraft:limit_count",limit:{min:5,max:2}}"#,
    r#"item modify entity @s hotbar.1 {type:"minecraft:limit_count",limit:{min:5,max:2}}"#,
    r#"item modify entity @s hotbar.2 {type:"minecraft:limit_count",limit:{min:2,max:5}}"#,
    "data get entity @s Inventory",
    r#"item modify entity @s hotbar.2 {type:"minecraft:set_count",count:{type:"minecraft:div",left:-2147483648,right:-1}}"#,
    r#"item modify entity @s hotbar.2 {type:"minecraft:set_count",count:{type:"minecraft:div",left:-2147483647,right:-1}}"#,
    "data get entity @s Inventory",
    "clear",
];

fn limits(session: &mut Session) {
    run(session, LINES);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, limits)])
}
