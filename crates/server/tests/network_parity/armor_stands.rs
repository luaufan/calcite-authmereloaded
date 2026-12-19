use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::{self, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::spawned::type_id;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::waits::STEP;
use super::sight::punch;

const SETTLE: Duration = Duration::from_millis(1500);
const WOBBLE_TICKS: u64 = 10;
const FALL_TICKS: u64 = 40;
const BURN_TICKS: u64 = 30;
const DISPENSE_TICKS: u64 = 5;
const ARMOR_STAND: &str = "minecraft:armor_stand";
const NEAREST: &str = "@e[type=armor_stand,limit=1,sort=nearest]";
const PLACED: [&str; 3] = ["x=3.5,y=-60,z=5.5", "x=1.5,y=-60.5,z=5.5", "x=5.5,y=-60,z=5.5"];
const SAVED: &[&str] = &[
    "Pos", "Rotation", "Health", "Invisible", "Small", "ShowArms", "DisabledSlots", "NoBasePlate", "Marker", "Pose", "equipment", "CustomName", "Fire",
    "NoGravity", "drop_chances", "PersistenceRequired", "LeftHanded", "CanPickUpLoot",
];

const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamemode survival",
    "tp @s 3.5 -60 8.5 180 0",
    "setblock 1 -61 5 minecraft:smooth_stone_slab",
    "setblock 5 -60 4 minecraft:stone",
    r#"item replace entity @s weapon.mainhand with minecraft:armor_stand[custom_name="Stan"] 4"#,
    "tick freeze",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), "armor_stands", &[(OPERATOR, stands)])
}

fn run(session: &mut Session, command: &str) {
    commands::run(session, &[command]);
}

fn last_stand(session: &Session) -> i32 {
    let kind = type_id(ARMOR_STAND);
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("a stand was spawned")
}

fn use_at(target: i32, height: f64) -> Vec<u8> {
    play::interact(&play::InteractRequest { entity: target, hand: 0, location: [0.0, height, 0.0], secondary: false })
}

fn show_saved(session: &mut Session, selector: &str) {
    for key in SAVED {
        run(session, &format!(r#"tellraw @s {{"nbt":"{key}","entity":"{selector}"}}"#));
    }
}

fn hold(session: &mut Session, item: &str) {
    run(session, &format!("item replace entity @s weapon.mainhand with {item}"));
}

fn stands(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in SETUP {
        run(session, command);
    }
    placing(session);
    let dressed = dressing(session);
    breaking(session, dressed);
    variants(session);
    damage(session);
    dispensing(session);
    run(session, "kill @e[type=item]");
    run(session, "tick unfreeze");
}

fn placing(session: &mut Session) {
    session.transcript.mask_mob_heads = true;
    let clicks = Sequence::default();
    session.step("places a stand on the floor", &[clicks.click(MAIN_HAND, [3, -61, 5], Direction::Up, [0.5, 1.0, 0.5])], SETTLE);
    session.step("can't place one where it stands", &[clicks.click(MAIN_HAND, [3, -61, 5], Direction::Up, [0.5, 1.0, 0.5])], SETTLE);
    session.step("can't place one under a block", &[clicks.click(MAIN_HAND, [5, -60, 4], Direction::Down, [0.5, 0.0, 0.5])], SETTLE);
    session.step("places one on a slab", &[clicks.click(MAIN_HAND, [1, -61, 5], Direction::Up, [0.5, 0.5, 0.5])], SETTLE);
    run(session, "tp @s 3.5 -60 8.5 135 0");
    session.step("places one against a wall", &[clicks.click(MAIN_HAND, [5, -60, 4], Direction::South, [0.5, 0.5, 1.0])], SETTLE);
    for spot in PLACED {
        show_saved(session, &format!("@e[type=armor_stand,limit=1,{spot},distance=..0.6]"));
    }
    session.transcript.mask_mob_heads = false;
    run(session, "tp @s 3.5 -60 8.5 180 0");
    for spot in PLACED {
        run(session, &format!("kill @e[type=armor_stand,{spot},distance=..0.6]"));
    }
}

fn dressing(session: &mut Session) -> [i32; 2] {
    run(session, r#"summon minecraft:armor_stand 3.5 -60 6.5 {Tags:["dressed"]}"#);
    let stand = last_stand(session);
    hold(session, "minecraft:iron_helmet");
    session.step("puts a helmet on", &[use_at(stand, 1.8)], SETTLE);
    hold(session, "minecraft:diamond_chestplate 2");
    session.step("puts one chestplate on", &[use_at(stand, 1.2)], SETTLE);
    session.step("can't swap a stack of chestplates", &[use_at(stand, 1.2)], SETTLE);
    hold(session, "minecraft:stick");
    session.step("can't give an armless stand a stick", &[use_at(stand, 0.5)], SETTLE);
    hold(session, "minecraft:air");
    session.step("takes the helmet back", &[use_at(stand, 1.8)], SETTLE);
    session.step("takes the chestplate back", &[use_at(stand, 1.2)], SETTLE);
    hold(session, "minecraft:golden_boots");
    session.step("puts boots on", &[use_at(stand, 0.2)], SETTLE);
    show_saved(session, "@e[tag=dressed,limit=1]");
    run(session, r#"summon minecraft:armor_stand 2.5 -60 6.5 {ShowArms:1b,Tags:["armed"]}"#);
    let armed = last_stand(session);
    hold(session, "minecraft:stick");
    session.step("gives an armed stand a stick", &[use_at(armed, 0.5)], SETTLE);
    hold(session, "minecraft:shield");
    session.step("gives it a shield", &[use_at(armed, 0.5)], SETTLE);
    hold(session, "minecraft:air");
    session.step("takes the stick back", &[use_at(armed, 0.5)], SETTLE);
    session.step("takes the shield from the other hand", &[use_at(armed, 0.5)], SETTLE);
    run(session, r#"summon minecraft:armor_stand 4.5 -60 6.5 {DisabledSlots:4144959,ShowArms:1b,equipment:{head:{id:"minecraft:stone",count:1}}}"#);
    let locked = last_stand(session);
    session.step("can't take from a locked stand", &[use_at(locked, 1.8)], SETTLE);
    hold(session, "minecraft:iron_boots");
    session.step("can't dress a locked stand", &[use_at(locked, 0.2)], SETTLE);
    run(session, "gamemode creative");
    hold(session, "minecraft:leather_leggings");
    session.step("dresses the armed stand in creative", &[use_at(armed, 0.6)], SETTLE);
    hold(session, "minecraft:name_tag[custom_name=\"Tagged\"]");
    session.step("names the armed stand", &[use_at(armed, 1.0)], SETTLE);
    show_saved(session, "@e[tag=armed,limit=1]");
    run(session, "gamemode survival");
    run(session, "kill @e[type=armor_stand,tag=!dressed,tag=!armed]");
    [stand, armed]
}

fn breaking(session: &mut Session, [stand, armed]: [i32; 2]) {
    run(session, "gamemode creative");
    session.step("breaks the armed stand in creative", &[play::attack(armed), punch()], SETTLE);
    run(session, "gamemode survival");
    session.step("hits the stand", &[play::attack(stand), punch()], SETTLE);
    step_ticks_at_once(session, WOBBLE_TICKS);
    session.step("hits it again later", &[play::attack(stand), punch()], SETTLE);
    session.step("breaks it with a quick hit", &[play::attack(stand), punch()], SETTLE);
    run(session, "kill @e[type=item]");
    run(session, "gamemode adventure");
    run(session, r#"summon minecraft:armor_stand 3.5 -60 6.5 {Tags:["kept"]}"#);
    let kept = last_stand(session);
    session.step("can't break a stand in adventure", &[play::attack(kept), punch()], SETTLE);
    run(session, "gamemode survival");
    run(session, "kill @e[tag=kept]");
}

fn variants(session: &mut Session) {
    run(session, r#"summon minecraft:armor_stand 3.5 -60 6.5 {Small:1b,NoBasePlate:1b,Invisible:1b,Pose:{Head:[10f,370f,-20f],LeftArm:[-10f,0f,-10f]}}"#);
    show_saved(session, NEAREST);
    let small = last_stand(session);
    run(session, "effect give @e[type=armor_stand] glowing infinite 0 true");
    step_ticks_at_once(session, 2);
    run(session, "effect clear @e[type=armor_stand] glowing");
    step_ticks_at_once(session, 2);
    session.step("can't break an invisible stand", &[play::attack(small), punch()], SETTLE);
    run(session, "kill @e[type=armor_stand]");
    run(session, r#"summon minecraft:armor_stand 3.5 -60 6.5 {Marker:1b,NoGravity:1b}"#);
    show_saved(session, NEAREST);
    run(session, "kill @e[type=armor_stand]");
    let sync = commands::synced_command(session, r#"summon minecraft:armor_stand 3.5 -54 6.5 {Tags:["faller"]}"#, STEP);
    commands::step_ticks_on_sync(session, sync + 1, FALL_TICKS);
    show_saved(session, NEAREST);
}

fn damage(session: &mut Session) {
    run(session, "damage @e[tag=faller,limit=1] 1 minecraft:in_fire");
    show_saved(session, NEAREST);
    run(session, "damage @e[tag=faller,limit=1] 1 minecraft:in_fire");
    step_ticks_at_once(session, BURN_TICKS);
    run(session, "damage @e[tag=faller,limit=1] 1 minecraft:on_fire");
    show_saved(session, NEAREST);
    run(session, "damage @e[tag=faller,limit=1] 1 minecraft:fall");
    run(session, r#"summon minecraft:armor_stand 2.5 -60 6.5 {Tags:["blown"],equipment:{feet:{id:"minecraft:iron_boots",count:1}}}"#);
    run(session, "damage @e[tag=blown,limit=1] 1 minecraft:explosion");
    run(session, "kill @e[type=item]");
    run(session, "kill @e[tag=faller]");
}

fn dispensing(session: &mut Session) {
    run(session, r#"setblock 6 -60 8 minecraft:dispenser[facing=north]{Items:[{Slot:0b,id:"minecraft:armor_stand",count:2,components:{"minecraft:custom_name":"Disp"}}]}"#);
    session.transcript.mask_mob_heads = true;
    run(session, "setblock 6 -59 8 minecraft:redstone_block");
    step_ticks_at_once(session, DISPENSE_TICKS);
    run(session, "setblock 6 -59 8 minecraft:air");
    step_ticks_at_once(session, DISPENSE_TICKS);
    run(session, "setblock 6 -59 8 minecraft:redstone_block");
    step_ticks_at_once(session, DISPENSE_TICKS);
    session.transcript.mask_mob_heads = false;
    show_saved(session, "@e[type=armor_stand,limit=1,x=6.5,y=-60,z=7.5,distance=..0.6]");
    run(session, "kill @e[type=armor_stand]");
}
