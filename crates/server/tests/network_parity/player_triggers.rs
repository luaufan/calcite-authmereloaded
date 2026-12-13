use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, PlayerAction};

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::last_spawned;

pub const GROUP: &str = "player-triggers";
const SETTLE: Duration = Duration::from_millis(1500);
const STRIKE: Duration = Duration::from_secs(3);
const LAVA_TICKS: Duration = Duration::from_millis(2500);
const BEACON_STEP: Duration = Duration::from_secs(5);
const MEAL: Duration = Duration::from_millis(2500);
const STEP: Duration = Duration::from_millis(500);
const PERFORM_RESPAWN: i32 = 0;
const ANY_ENTITY: i32 = 0;
const FACING: [f32; 2] = [0.0, 10.0];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];

const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "gamerule mob_drops false",
    "gamerule advance_time false",
    "gamerule fire_spread_radius_around_player 0",
    "difficulty peaceful",
    "gamemode creative",
    "tp @s 0.5 -60 0.5 0 0",
];
const GOLD: &[&str] = &["setblock 3 -61 0 gold_block", "tp @s 3.5 -60 0.5"];
const OFF_GOLD: &[&str] = &["tp @s 0.5 -60 0.5", "setblock 3 -61 0 grass_block"];
const FAR_BOLT: &[&str] = &[
    r#"summon pig 20.5 -60 0.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;9,9,1,1]}"#,
    "summon lightning_bolt 30.5 -60 0.5",
];
const BYSTANDER_GONE: &[&str] = &["kill @e[type=pig]"];
const NEAR_BOLT: &[&str] = &["summon lightning_bolt 4.5 -60 0.5"];
const TWO_APPLES: &[&str] = &["item replace entity @s weapon.mainhand with apple 2"];
const LAST_APPLE: &[&str] = &["item replace entity @s weapon.mainhand with apple 1"];
const SNOWMAN: &[&str] = &["tick freeze", "fill 0 -60 4 0 -59 4 snow_block", "item replace entity @s weapon.mainhand with carved_pumpkin"];
const MELTED: &[&str] = &["kill @e[type=snow_golem]", "tick unfreeze"];
const VICTIM: &[&str] = &[
    "item replace entity @s weapon.mainhand with air",
    r#"summon pig 0.5 -60 6.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;9,9,1,2]}"#,
    "damage 00000009-0000-0009-0000-000100000002 100 minecraft:player_attack by @s",
];
const BEACON: &[&str] = &["tick freeze", "fill 10 -61 10 12 -61 12 iron_block", "setblock 11 -60 11 beacon", "tp @s 5.5 -60 5.5"];
const BEACON_CHECK: &[&str] = &["tick step 80"];
const NO_BEACON: &[&str] = &["setblock 11 -60 11 air", "fill 10 -61 10 12 -61 12 grass_block", "tp @s 0.5 -60 0.5", "tick unfreeze"];
const LAVA_RIDE: &[&str] = &[
    "fill 20 -61 10 22 -61 12 lava",
    r#"summon strider 21.5 -61 11.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;9,9,1,3]}"#,
    "ride @s mount 00000009-0000-0009-0000-000100000003",
];
const ASHORE: &[&str] = &["ride @s dismount", "kill @e[type=strider]", "fill 20 -61 10 22 -61 12 grass_block", "tp @s 0.5 -60 0.5"];
const KILLER: &[&str] = &[
    "difficulty easy",
    r#"summon zombie 0.5 -60 -5.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;9,9,1,4]}"#,
    "gamemode survival",
    "damage @s 1000 minecraft:mob_attack by 00000009-0000-0009-0000-000100000004",
];
const BEDTIME: &[&str] = &[
    "kill @e[type=zombie]",
    "time set 18000",
    "setblock 0 -60 -3 red_bed[part=foot,facing=north]",
    "setblock 0 -60 -4 red_bed[part=head,facing=north]",
    "tp @s 0.5 -59.4375 -3.5 180 60",
];
const MORNING: &[&str] = &[
    "setblock 0 -60 -4 air",
    "setblock 0 -60 -3 air",
    "time set 1000",
    "gamemode creative",
    "setblock 21 -62 11 stone",
    "setblock 21 -62 11 dirt",
];

const WOLF: &[&str] = &[
    "tp @s 0.5 -60 0.5 0 0",
    r#"summon wolf 0.5 -60 2.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;9,9,1,5]}"#,
    "item replace entity @s weapon.mainhand with bone",
];
const FEEDS: usize = 8;
const NO_WOLF: &[&str] = &["kill @e[type=wolf]", "item replace entity @s weapon.mainhand with air"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, feats)])
}

fn feats(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    let operator = Sequence::default();
    run(session, SETUP);
    session.listen("settles", SETTLE);
    run(session, GOLD);
    session.listen("stands on gold", SETTLE);
    run(session, OFF_GOLD);
    run(session, FAR_BOLT);
    session.listen("a bolt strikes beside a pig, far away", STRIKE);
    run(session, BYSTANDER_GONE);
    session.listen("the pig dies", SETTLE);
    run(session, NEAR_BOLT);
    session.listen("a bolt strikes four blocks from the operator", STRIKE);
    run(session, TWO_APPLES);
    session.step("eats one of two apples", &[operator.use_item(MAIN_HAND, FACING)], MEAL);
    run(session, LAST_APPLE);
    session.step("eats its last apple", &[operator.use_item(MAIN_HAND, FACING)], MEAL);
    run(session, SNOWMAN);
    session.step("builds a snow golem", &[operator.place_on_top([0, -59, 4])], STEP);
    run(session, MELTED);
    session.listen("the snow golem's body goes", SETTLE);
    run(session, VICTIM);
    session.listen("kills a pig", SETTLE);
    run(session, BEACON);
    run(session, BEACON_CHECK);
    session.listen("the beacon lights up", BEACON_STEP);
    run(session, NO_BEACON);
    run(session, LAVA_RIDE);
    session.listen("rides a strider in lava", SETTLE);
    run(session, ASHORE);
    session.listen("the lava's pending ticks run out", LAVA_TICKS);
    run(session, KILLER);
    session.listen("a zombie kills the operator", SETTLE);
    session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    run(session, BEDTIME);
    session.listen("the zombie's body goes", SETTLE);
    session.step("sleeps in a bed", &[operator.click(MAIN_HAND, [0, -60, -3], Direction::Up, TOP)], SETTLE);
    session.step("gets up", &[play::player_command(ANY_ENTITY, PlayerAction::StopSleeping)], SETTLE);
    run(session, MORNING);
    tame(session);
}

fn tame(session: &mut Session) {
    run(session, WOLF);
    let wolf = last_spawned(session, "minecraft:wolf");
    let fed = play::interact(&play::InteractRequest { entity: wolf, hand: MAIN_HAND, location: [0.0, 0.5, 0.0], secondary: false });
    for feed in 1..=FEEDS {
        session.step(&format!("feeds the wolf bone {feed}"), std::slice::from_ref(&fed), STEP);
    }
    run(session, NO_WOLF);
}
