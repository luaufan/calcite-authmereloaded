use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play;

use super::farm::{alone, commands};
use super::interaction::{MAIN_HAND, Sequence, select};
use super::party::{Party, compare_parties};
use super::placing::ground;
use super::players::OPERATOR;

pub const GROUP: &str = "container-loot";
const SETTLE: Duration = Duration::from_millis(1500);
const SEEDED_CHEST: i16 = 0;
const UNSEEDED_BARREL: i16 = 1;
const SHULKER_BOX: i16 = 2;
const CHEST: [i32; 3] = [2, -60, 0];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "clear",
    r#"item replace entity @s hotbar.0 with chest[container_loot={loot_table:"minecraft:chests/simple_dungeon",seed:7}]"#,
    r#"item replace entity @s hotbar.1 with barrel[container_loot={loot_table:"minecraft:chests/village/village_weaponsmith"}]"#,
    r#"item replace entity @s hotbar.2 with white_shulker_box[container_loot={loot_table:"minecraft:chests/igloo_chest",seed:5}]"#,
    "tick freeze",
];
const DRAINING: &[&str] = &["setblock -2 -61 0 hopper", "tick step 40"];
const LOOKS: &[&str] = &[
    "data get block 2 -60 0",
    "data get block -2 -60 0",
    "data get block -2 -61 0 Items",
    "data get block 0 -60 2",
    "setblock 0 -60 2 air destroy",
    "tick step 2",
    "data get entity @e[type=item,limit=1] Item",
];

fn looting(party: &mut Party<'_>) {
    alone(party);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    commands(party, SETUP, SETTLE);
    let hand = Sequence::default();
    party.step_for(OPERATOR, "places a seeded loot chest", &[select(SEEDED_CHEST), hand.place_on_top(ground(2, 0))], SETTLE);
    party.step_for(OPERATOR, "places an unseeded loot barrel", &[select(UNSEEDED_BARREL), hand.place_on_top(ground(-2, 0))], SETTLE);
    party.step_for(OPERATOR, "places a seeded loot shulker box", &[select(SHULKER_BOX), hand.place_on_top(ground(0, 2))], SETTLE);
    party.step_for(OPERATOR, "opens the loot chest", &[hand.click(MAIN_HAND, CHEST, Direction::Up, TOP)], SETTLE);
    let container = party.session(OPERATOR).transcript.container;
    party.step_for(OPERATOR, "closes the chest", &[play::container_close(container)], SETTLE);
    commands(party, DRAINING, SETTLE);
    commands(party, LOOKS, SETTLE);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, looting)
}
