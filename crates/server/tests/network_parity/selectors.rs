use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const CROWD: &[&str] = &[
    "tp @s 0.5 -60 0.5",
    r#"summon pig 3.5 -60 0.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,0,1],CustomName:"Alpha",Tags:["near","pig"],Rotation:[90f,0f]}"#,
    r#"summon pig 20.5 -60 0.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,0,2],CustomName:"Bravo",Rotation:[-90f,30f]}"#,
    r#"summon item -5.5 -60 2.5 {Item:{id:"minecraft:coal"},PickupDelay:32767s,Age:-32768s,UUID:[I;0,0,0,3],Tags:["drop"]}"#,
    r#"summon pig 0.5 -44 0.5 {NoAI:1b,Silent:1b,NoGravity:1b,UUID:[I;0,0,0,4],CustomName:"Delta",Rotation:[0f,0f]}"#,
    r#"summon falling_block -20.5 -55 -20.5 {NoGravity:1b,BlockState:{Name:"minecraft:sand"},Time:-100000,UUID:[I;0,0,0,5]}"#,
    "summon experience_orb -30.5 -60 0.5 {Value:5s,UUID:[I;0,0,0,7]}",
    r#"summon pig 3.5 -60 5.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,0,8],CustomName:"Echo",Tags:["near"],Rotation:[180f,-20f]}"#,
];

const SETTLE: Duration = Duration::from_millis(1500);

const SELECTORS: &[&str] = &[
    "@e",
    "@e[type=pig]",
    "@e[type=!pig]",
    "@e[type=!pig,type=!item]",
    "@e[type=#minecraft:followable_friendly_mobs]",
    "@e[type=!#minecraft:followable_friendly_mobs]",
    "@e[type=player]",
    "@e[distance=..10]",
    "@e[distance=4..21]",
    "@e[x=0,y=-60,z=0,dx=10,dy=20,dz=10]",
    "@e[x=-40,y=-70,z=-40,dx=80,dy=40,dz=80]",
    "@e[dx=-30,dy=0,dz=0]",
    "@e[x=20,y=-60,z=0,distance=..2]",
    "@e[sort=nearest]",
    "@e[sort=furthest]",
    "@e[sort=furthest,limit=2]",
    "@e[limit=3]",
    "@n",
    "@n[type=pig]",
    "@n[type=!player]",
    "@e[sort=nearest,x=40,y=-60,z=0,limit=2]",
    "@e[name=Alpha]",
    "@e[name=!Alpha]",
    "@e[name=\"Experience Orb\"]",
    "@e[name=Coal]",
    "@e[name=\"Falling Sand\"]",
    "@e[tag=near]",
    "@e[tag=!near]",
    "@e[tag=]",
    "@e[tag=near,tag=pig]",
    "@e[nbt={NoAI:1b}]",
    "@e[nbt=!{NoAI:1b}]",
    "@e[nbt={Item:{id:\"minecraft:coal\"}}]",
    "@e[nbt={Tags:[\"pig\"]}]",
    "@e[nbt={OnGround:1b}]",
    "@e[x_rotation=10..]",
    "@e[y_rotation=80..100]",
    "@e[y_rotation=170..-170]",
    "@e[level=0..]",
    "@e[gamemode=!spectator]",
    "@e[advancements={minecraft:story/root=false}]",
    "00000000-0000-0000-0000-000000000005",
    "00000000-0000-0000-0000-000000000009",
];

const SCORES: &[&str] = &[
    "scoreboard objectives add points dummy",
    "scoreboard players set 00000000-0000-0000-0000-000000000001 points 5",
    "scoreboard players set @e[type=item] points 2",
    "tellraw @s {selector:\"@e[scores={points=1..}]\"}",
    "tellraw @s {selector:\"@e[scores={points=3..}]\"}",
    "scoreboard players get @e[name=Alpha,limit=1] points",
    "scoreboard players list",
    "team add red",
    "team modify red color red",
    "team join red 00000000-0000-0000-0000-000000000002",
    "team join red @e[type=item]",
    "tellraw @s {selector:\"@e[team=red]\"}",
    "tellraw @s {selector:\"@e[team=!red,type=!player]\"}",
    "tellraw @s {selector:\"@e[team=]\"}",
    "execute if entity @e[type=pig]",
    "execute unless entity @e[type=pig,name=Zulu]",
    "say @e[type=pig]",
    "say @e[limit=2,sort=nearest]",
    r#"summon pig -6.5 -60 -6.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,0,10],CustomName:{keybind:"key.jump"}}"#,
    r#"summon pig -8.5 -60 -6.5 {NoAI:1b,Silent:1b,UUID:[I;0,0,0,11],CustomName:{selector:"@p",extra:[{keybind:"key.sneak"},{score:{name:"x",objective:"points"}}]}}"#,
    "execute if entity @e[name=key.jump]",
    "execute if entity @e[name=\"@pkey.sneak\"]",
    "execute if entity @e[name=]",
];

const MOVED: &[&str] = &[
    "tellraw @s {selector:\"@e[distance=..5]\"}",
    "tellraw @s {selector:\"@e[limit=1]\"}",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "selectors", &[(OPERATOR, select)])
}

fn select(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    settle(session, CROWD);
    let shown: Vec<String> = SELECTORS
        .iter()
        .map(|selector| format!("tellraw @s {{selector:\"{}\"}}", selector.replace('"', "\\\"")))
        .collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    run(session, &shown);
    run(session, SCORES);
    settle(session, &["tp @s 0.5 -44 2.5"]);
    run(session, MOVED);
    settle(session, &["tp @s 0.5 -60 0.5"]);
}

pub fn settle(session: &mut Session, commands: &[&str]) {
    for command in commands {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
}
