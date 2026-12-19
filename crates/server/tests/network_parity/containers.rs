use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput, ContainerClick};

use super::interaction::{MAIN_HAND, Sequence};
use super::party::{Party, compare_parties};
use super::players::OPERATOR;

use ClickInput::{Pickup, QuickMove};

pub const PEEKER: &str = "Peeker";
pub const SETUP: &[&str] = &["gamerule random_tick_speed 0"];

const SINGLE: [i32; 3] = [2, -60, 0];
const DOUBLE: [i32; 3] = [2, -60, 2];
const DOUBLE_LEFT: [i32; 3] = [2, -60, 3];
const BARREL: [i32; 3] = [2, -60, -2];
const SHULKER: [i32; 3] = [0, -60, -3];
const DISPENSER: [i32; 3] = [-2, -60, 0];
const DROPPER: [i32; 3] = [-2, -60, 2];
const ENDER: [i32; 3] = [0, -60, 3];
const TRAPPED: [i32; 3] = [-2, -60, -2];
const HOPPER: [i32; 3] = [-2, -60, -1];
const HOPPER_PLACING: &[&str] = &[
    r#"setblock -2 -60 -1 hopper{CustomName:"Funnel",Items:[{Slot:2b,id:"minecraft:redstone",count:7}]}"#,
    "item replace entity @s hotbar.3 with glowstone_dust 20",
];
const SPILLED: [i32; 3] = [4, -60, -2];
const SPILLING: &str = r#"setblock 4 -60 -2 barrel[facing=up]{Items:[{Slot:4b,id:"minecraft:coal",count:9},{Slot:7b,id:"minecraft:flint",count:3}]}"#;
const REPLACEMENT: &str = r#"setblock 4 -60 4 dispenser[facing=up]{Items:[{Slot:0b,id:"minecraft:gold_ingot",count:5}]}"#;
const TOP: [f32; 3] = [0.5, 1.0, 0.5];

const PLACING: &[&str] = &[
    r#"setblock 2 -60 0 chest[facing=west]{Items:[{Slot:0b,id:"minecraft:diamond",count:3},{Slot:13b,id:"minecraft:stick",count:16}]}"#,
    r#"setblock 2 -60 2 chest[facing=west,type=right]{Items:[{Slot:26b,id:"minecraft:apple",count:2}]}"#,
    r#"setblock 2 -60 3 chest[facing=west,type=left]{CustomName:"Hoard",Items:[{Slot:0b,id:"minecraft:bread",count:4}]}"#,
    r#"setblock 2 -60 -2 barrel[facing=up]{Items:[{Slot:4b,id:"minecraft:coal",count:9}]}"#,
    r#"setblock 0 -60 -3 shulker_box{Items:[{Slot:1b,id:"minecraft:iron_ingot",count:6}]}"#,
    r#"setblock -2 -60 0 dispenser[facing=up]{Items:[{Slot:4b,id:"minecraft:arrow",count:12}]}"#,
    "setblock -2 -60 2 dropper[facing=up]",
    "setblock 0 -60 3 ender_chest[facing=north]",
    "setblock -2 -60 -2 trapped_chest[facing=east]",
    "setblock -3 -60 -2 redstone_lamp",
    "clear",
    "item replace entity @s hotbar.0 with stone 40",
    "item replace entity @s hotbar.1 with shulker_box",
    "item replace entity @s hotbar.2 with cobblestone 64",
];

fn use_block(hand: &Sequence, pos: [i32; 3]) -> Vec<u8> {
    hand.click(MAIN_HAND, pos, Direction::Up, TOP)
}

pub fn click(party: &mut Party, actor: &str, label: &str, slot: i16, button: i8, input: ClickInput) {
    let session = party.session(actor);
    let packet = play::container_click(&ContainerClick {
        container: session.transcript.container,
        state_id: session.transcript.state_id,
        slot,
        button,
        input,
        changed: Vec::new(),
        carried: None,
    });
    party.step(actor, label, &[packet]);
}

pub fn close(party: &mut Party, actor: &str, label: &str) {
    let container = party.session(actor).transcript.container;
    party.step(actor, label, &[play::container_close(container)]);
}

pub fn command(party: &mut Party, actor: &str, command: &str) {
    party.step(actor, &format!("/{command}"), &[play::chat_command(command)]);
}

fn chests(party: &mut Party) {
    let keeper = Sequence::default();
    let peeker = Sequence::default();
    party.join(OPERATOR);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    command(party, OPERATOR, "tp @s 0.5 -60 0.5 -90 0");
    party.join(PEEKER);
    command(party, OPERATOR, "op Peeker");
    for line in PLACING {
        command(party, OPERATOR, line);
    }
    party.step(OPERATOR, "opens the chest", &[use_block(&keeper, SINGLE)]);
    click(party, OPERATOR, "takes the diamonds", 0, 0, Pickup);
    click(party, OPERATOR, "puts them in the inventory", 30, 0, Pickup);
    click(party, OPERATOR, "shifts stone into the chest", 54, 0, QuickMove);
    click(party, OPERATOR, "shifts sticks out", 13, 0, QuickMove);
    party.step(PEEKER, "opens the same chest", &[use_block(&peeker, SINGLE)]);
    click(party, PEEKER, "takes the stone", 0, 0, Pickup);
    click(party, PEEKER, "drops it in another slot", 20, 0, Pickup);
    close(party, OPERATOR, "closes the chest");
    close(party, PEEKER, "closes it too");
    party.step(OPERATOR, "opens the double chest", &[use_block(&keeper, DOUBLE)]);
    click(party, OPERATOR, "takes the apples", 26, 0, Pickup);
    click(party, OPERATOR, "puts them in the left half", 40, 0, Pickup);
    click(party, OPERATOR, "shifts cobblestone in", 83, 0, QuickMove);
    party.step(PEEKER, "opens the other half", &[use_block(&peeker, DOUBLE_LEFT)]);
    close(party, PEEKER, "closes the other half");
    party.step(PEEKER, "opens the ender chest", &[use_block(&peeker, ENDER)]);
    click(party, PEEKER, "takes the emeralds", 4, 0, Pickup);
    click(party, PEEKER, "puts them back further on", 10, 0, Pickup);
    party.step(OPERATOR, "opens the barrel over the chest", &[use_block(&keeper, BARREL)]);
    party.step(PEEKER, "opens the double chest over the ender chest", &[use_block(&peeker, DOUBLE)]);
    party.leave(PEEKER);
    click(party, OPERATOR, "shifts the coal out", 4, 0, QuickMove);
    close(party, OPERATOR, "closes the barrel");
    party.step(OPERATOR, "opens the shulker box", &[use_block(&keeper, SHULKER)]);
    click(party, OPERATOR, "tries to put a box in a box", 55, 0, QuickMove);
    click(party, OPERATOR, "takes the iron", 1, 0, Pickup);
    click(party, OPERATOR, "puts the iron back elsewhere", 2, 0, Pickup);
    close(party, OPERATOR, "closes the shulker box");
    party.step(OPERATOR, "opens the dispenser", &[use_block(&keeper, DISPENSER)]);
    click(party, OPERATOR, "shifts the arrows out", 4, 0, QuickMove);
    party.step(OPERATOR, "opens the dropper", &[use_block(&keeper, DROPPER)]);
    click(party, OPERATOR, "shifts the arrows in", 44, 0, QuickMove);
    close(party, OPERATOR, "closes the dropper");
    party.step(OPERATOR, "opens the trapped chest", &[use_block(&keeper, TRAPPED)]);
    close(party, OPERATOR, "closes the trapped chest");
    party.step(OPERATOR, "reopens the trapped chest", &[use_block(&keeper, TRAPPED)]);
    command(party, OPERATOR, "setblock -2 -60 -2 air");
    command(party, OPERATOR, "setblock -2 -60 -2 trapped_chest[facing=east]");
    party.step(OPERATOR, "opens the replacement trapped chest", &[use_block(&keeper, TRAPPED)]);
    close(party, OPERATOR, "closes the replacement trapped chest");
    command(party, OPERATOR, "setblock 2 -59 0 stone");
    party.step(OPERATOR, "opens the blocked chest", &[keeper.click(MAIN_HAND, SINGLE, Direction::West, [0.0, 0.5, 0.5])]);
    command(party, OPERATOR, "setblock 0 -59 -3 stone");
    party.step(OPERATOR, "opens the blocked shulker box", &[keeper.click(MAIN_HAND, SHULKER, Direction::West, [0.0, 0.5, 0.5])]);
    command(party, OPERATOR, "setblock 2 -59 0 air");
    party.step(OPERATOR, "opens the chest again", &[use_block(&keeper, SINGLE)]);
    command(party, OPERATOR, "setblock 2 -60 0 air");
    party.step(OPERATOR, "opens the double chest last", &[use_block(&keeper, DOUBLE)]);
    close(party, OPERATOR, "closes the double chest");
    for line in HOPPER_PLACING {
        command(party, OPERATOR, line);
    }
    party.step(OPERATOR, "opens the hopper", &[use_block(&keeper, HOPPER)]);
    click(party, OPERATOR, "shifts the redstone out", 2, 0, QuickMove);
    click(party, OPERATOR, "shifts glowstone in", 35, 0, QuickMove);
    click(party, OPERATOR, "takes half the glowstone", 0, 1, Pickup);
    click(party, OPERATOR, "puts it in the last slot", 4, 0, Pickup);
    close(party, OPERATOR, "closes the hopper");
    command(party, OPERATOR, SPILLING);
    party.step(OPERATOR, "opens a full barrel", &[use_block(&keeper, SPILLED)]);
    party.session(OPERATOR).transcript.scattered_drops = true;
    command(party, OPERATOR, "setblock 4 -60 -2 air destroy");
    command(party, OPERATOR, REPLACEMENT);
    party.step(OPERATOR, "opens the dispenser again", &[use_block(&keeper, DISPENSER)]);
    command(party, OPERATOR, "clone 4 -60 4 4 -60 4 -2 -60 0");
    click(party, OPERATOR, "clicks the replaced dispenser", 0, 0, Pickup);
    party.leave(OPERATOR);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "containers", chests)
}
