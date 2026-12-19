use std::net::SocketAddr;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "command-corners";
const EXPERIENCE: &[&str] = &[
    "experience set @s 5 levels",
    "experience set @s 30 points",
    "experience query @s levels",
    "experience query @s points",
    "experience set @s 9999 points",
    "experience set @s 0 points",
    "experience set @s 0 levels",
    "experience query @s points",
];
const CLONES: &[&str] = &[
    "gamerule random_tick_speed 0",
    "fill 0 -60 4 2 -58 6 stone",
    "setblock 1 -59 5 air",
    "setblock 0 -60 4 oak_planks",
    "clone 0 -60 4 2 -58 6 1 -60 5 masked force",
    "clone 0 -60 4 2 -58 6 1 -60 5 masked",
    "clone 0 -60 4 2 -58 6 10 -60 4 filtered stone",
    "clone 0 -60 4 2 -58 6 10 -60 4 strict filtered stone",
    "clone 0 -60 4 2 -58 6 10 -60 4 strict filtered oak_planks move",
    "execute if blocks 0 -60 4 2 -58 6 10 -60 4 all",
    "fill 0 -60 4 12 -58 8 air",
];
const RANDOMS: &[&str] = &[
    "random roll 1..100 corner:dice",
    "random reset *",
    "random reset * 7",
    "random reset * 7 false true",
    "random reset corner:dice 3 true false",
    "random roll 1..100 corner:dice",
];
const SOUNDS: &[&str] = &["playsound minecraft:block.note_block.harp record @s", "stopsound @s *", "stopsound @s * minecraft:block.note_block.harp", "stopsound @s"];
const FACING: &[&str] = &[
    r#"summon armor_stand 6.5 -60 0.5 {NoGravity:1b,Tags:["mark"]}"#,
    "tp @s 0.5 -60 0.5 facing 0.5 -55 10.5",
    "data get entity @s Rotation",
    "teleport @s 0.5 -60 0.5 facing entity @e[tag=mark,limit=1]",
    "data get entity @s Rotation",
    "teleport @s 0.5 -60 0.5 facing entity @e[tag=mark,limit=1] feet",
    "data get entity @s Rotation",
    "teleport @s 0.5 -60 0.5 facing entity @e[tag=nobody,limit=1]",
    "kill @e[tag=mark]",
    "tp @s 0.5 -60 0.5 0 0",
];
const RULES: &[&str] = &[
    "gamerule minecraft:pvp",
    "gamerule minecraft:pvp false",
    "gamerule pvp",
    "gamerule minecraft:pvp true",
    "gamerule players_nether_portal_default_delay",
    "gamerule minecraft:players_nether_portal_default_delay 0",
    "gamerule players_nether_portal_default_delay 80",
    "gamerule minecraft:max_snow_accumulation_height 9",
    "gamerule max_snow_accumulation_height",
    "gamerule max_snow_accumulation_height 1",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, corners)])
}

fn corners(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for part in [EXPERIENCE, CLONES, RANDOMS, SOUNDS, FACING, RULES] {
        run(session, part);
    }
}
