use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "den-variants";
const LITTER: i32 = 8;
const SETUP: &[&str] = &["tp @s 7.5 -60 4.5 180 0", "gamerule natural_health_regeneration false", "tick freeze"];
const LOOKS: &[&str] = &[
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=cat]"}"#,
    r#"tellraw @s {"nbt":"sound_variant","entity":"@e[type=cat]"}"#,
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=wolf]"}"#,
    r#"tellraw @s {"nbt":"sound_variant","entity":"@e[type=wolf]"}"#,
    r#"tellraw @s {"nbt":"variant","entity":"@e[type=chicken]"}"#,
    "gamerule send_command_feedback false",
    "execute as @e[type=wolf] run attribute @s knockback_resistance base set 1",
    "execute as @e[type=wolf] run damage @s 1",
    "gamerule send_command_feedback true",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, den)])
}

fn den(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let summons: Vec<String> = (0..LITTER)
        .flat_map(|index| {
            let x = index * 2;
            [format!("summon cat {x}.5 -60 0.5"), format!("summon wolf {x}.5 -60 3.5"), format!("summon chicken {x}.5 -60 6.5")]
        })
        .collect();
    run(session, &summons.iter().map(String::as_str).collect::<Vec<_>>());
    run(session, LOOKS);
}
