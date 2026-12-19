use std::time::Duration;

use calcite_protocol::configuration;
use calcite_protocol::play::{self, ItemAction};

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::login::{self, Scenario, Send, hello};
use super::pair::Pair;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

const JOINER: &str = "Enchanter";

const CHARGE: Duration = Duration::from_millis(2500);
const SETTLE: Duration = Duration::from_millis(1000);
const DOWN: [f32; 2] = [-90.0, 90.0];
const WHISTLE_COMMANDS: &[&str] = &[
    "clear @s",
    "item replace entity @s weapon.mainhand with crossbow[enchantments={\"enchanttest:whistle\":1}]",
    "item replace entity @s hotbar.1 with arrow 2",
];

const SPARING_COMMANDS: &[&str] = &[
    "gamerule random_tick_speed 0",
    "clear @s",
    "gamemode survival",
    "tp @s 0.5 -60 0.5 0 0",
    "setblock 1 -60 1 candle",
    "item replace entity @s weapon.mainhand with flint_and_steel[enchantments={\"enchanttest:sparing\":1}]",
];
const SPARED_CANDLE: [i32; 3] = [1, -60, 1];
const SPARED_CHECKS: &[&str] = &[
    "execute if block 1 -60 1 candle[lit=true]",
    "data get entity @s SelectedItem",
    r#"summon pig 3.5 -60 3.5 {NoAI:1b,UUID:[I;7,7,7,7],equipment:{mainhand:{id:"minecraft:flint_and_steel",count:1,components:{"minecraft:enchantments":{"enchanttest:sparing":1}}}}}"#,
    "damage 00000007-0000-0007-0000-000700000007 4 minecraft:in_fire",
    "damage 00000007-0000-0007-0000-000700000007 4 minecraft:generic",
    "data get entity 00000007-0000-0007-0000-000700000007 Health",
    "setblock 6 -60 1 candle",
    r#"setblock 5 -60 1 dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:flint_and_steel",count:1,components:{"minecraft:enchantments":{"enchanttest:sparing":1}}}]}"#,
    "setblock 5 -60 0 redstone_block",
];
const DISPENSED_CHECKS: &[&str] = &["execute if block 6 -60 1 candle[lit=true]", "data get block 5 -60 1 Items"];

const ENCHANT_COMMANDS: &[&str] = &[
    "give @s minecraft:diamond_sword",
    "enchant @s enchanttest:zapper 4",
    "enchant @s enchanttest:zapper 5",
    "enchant @s minecraft:sharpness 3",
    "enchant @s minecraft:sharpness 4",
    "enchant @s enchanttest:burst",
    "give @s minecraft:bow",
    "enchant @s enchanttest:burst",
    "enchant @s minecraft:smite",
    "give @s minecraft:enchanted_book[stored_enchantments={\"enchanttest:zapper\":2}]",
];

pub fn compare(pair: &mut Pair) -> Vec<String> {
    let (vanilla, ours) = pair.addresses();
    let declined = configuration::select_known_packs_reply(&[]).expect("short");
    let scenarios = [
        Scenario { reaches_registries: true, ..Scenario::new("custom enchantments", vec![hello(JOINER)]) },
        Scenario {
            reply_packs: false,
            reaches_registries: true,
            configuration: vec![Send::Packet(declined)],
            ..Scenario::new("custom enchantments without the known packs", vec![hello(JOINER)])
        },
    ];
    let mut failures = login::compare_scenarios(&scenarios, (vanilla, None), (ours, None));
    failures.extend(compare_scenarios((vanilla, None), (ours, None), "custom enchantments", &[(OPERATOR, enchanted)]));
    failures
}

fn enchanted(session: &mut Session) {
    run(session, ENCHANT_COMMANDS);
    run(session, WHISTLE_COMMANDS);
    let hand = Sequence::default();
    session.step("loads a crossbow whose charging sounds are direct", &[hand.use_item(MAIN_HAND, DOWN)], CHARGE);
    session.step("lets go of the loaded crossbow", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    session.transcript.confirm_teleports = true;
    run(session, SPARING_COMMANDS);
    session.step("lights a candle with a flint and steel whose wear a loot requirement spares", &[hand.place_on_top(SPARED_CANDLE)], SETTLE);
    run(session, SPARED_CHECKS);
    session.step("lets a powered dispenser light a candle with its spared flint and steel", &[play::client_tick_end()], SETTLE);
    run(session, DISPENSED_CHECKS);
}
