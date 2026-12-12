use std::net::SocketAddr;
use std::time::Duration;

use super::commands::run;
use super::join::Session;
use super::mobs::use_on;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "voice-variants";
const SETTLE: Duration = Duration::from_millis(1500);
const LITTER: i32 = 8;
const SETUP: &[&str] = &["tp @s 7.5 -60 -1.5 0 0", "tick freeze"];
const NAMED: &[&str] = &[
    r#"summon chicken 3.5 -60 0.5 {sound_variant:"purr:clucky",UUID:[I;7,29,1,1],Tags:["clucky"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    r#"summon chicken 5.5 -60 0.5 {sound_variant:"purr:clucky",Age:-24000,UUID:[I;7,29,1,2],Tags:["chick"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    r#"summon cat 9.5 -60 0.5 {sound_variant:"purr:hoarse",Age:-24000,UUID:[I;7,29,1,3],Tags:["kitten"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
    r#"summon cat 7.5 -60 0.5 {sound_variant:"purr:hoarse",UUID:[I;7,29,1,4],Tags:["hoarse"],attributes:[{id:"minecraft:knockback_resistance",base:1.0d}]}"#,
];
const LOOKS: &[&str] = &[
    r#"tellraw @s {"nbt":"sound_variant","entity":"@e[type=cat,tag=!hoarse,tag=!kitten]"}"#,
    r#"tellraw @s {"nbt":"sound_variant","entity":"@e[type=chicken,tag=!clucky,tag=!chick]"}"#,
    r#"tellraw @s {"nbt":"sound_variant","entity":"@e[tag=hoarse]"}"#,
    "damage @e[tag=hoarse,limit=1] 1",
    "damage @e[tag=kitten,limit=1] 1",
    "damage @e[tag=clucky,limit=1] 1",
    "damage @e[tag=chick,limit=1] 1",
    "item replace entity @s weapon.mainhand with minecraft:cod 2",
];
const ENDINGS: &[&str] = &["kill @e[tag=clucky]", "kill @e[tag=kitten]", "kill @e[tag=hoarse]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, voices)])
}

fn voices(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let summons: Vec<String> = (0..LITTER)
        .flat_map(|index| {
            let x = index * 2;
            [format!("summon cat {x}.5 -60 3.5"), format!("summon chicken {x}.5 -60 6.5")]
        })
        .collect();
    run(session, &summons.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, NAMED);
    let hoarse = last_spawned(session, "minecraft:cat");
    run(session, LOOKS);
    session.step("feeds the hoarse cat", &[use_on(hoarse)], SETTLE);
    run(session, ENDINGS);
}
