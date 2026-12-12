use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "nautilus-variants";
const SCHOOL: i32 = 8;
const SETUP: &[&str] = &["tp @s 7.5 -60 -3.5 0 0", "tick freeze"];
const NAMED: &[&str] = &[
    r#"summon zombie_nautilus 2.5 -60 6.5 {variant:"deep:sunken",Tags:["named"]}"#,
    r#"summon zombie_nautilus 6.5 -60 6.5 {variant:"deep:missing",Tags:["named"]}"#,
];
const LOOKS: &[&str] = &[
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=zombie_nautilus,tag=!named]"}"#,
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=zombie_nautilus,tag=named]"}"#,
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, school)])
}

fn school(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let summons: Vec<String> = (0..SCHOOL).map(|index| format!("summon zombie_nautilus {}.5 -60 2.5", index * 2)).collect();
    run(session, &summons.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, NAMED);
    run(session, LOOKS);
}
