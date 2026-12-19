use std::net::SocketAddr;

use calcite_data::game_rules;
use calcite_data::packets::play::serverbound;

use super::commands::{ASKER, run};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

const SURVIVAL: u8 = 0;
const CREATIVE: u8 = 1;
const ADVENTURE: u8 = 2;
const SPECTATOR: u8 = 3;
const UNKNOWN_MODE: u8 = 9;
const EASY: u8 = 1;
const HARD: u8 = 3;
const WRAPPED_NORMAL: u8 = 6;
const CRAFTING_BOOK: u8 = 0;
const OPENED_TAB: u8 = 0;
const CLOSED_SCREEN: u8 = 1;
const CHEST: [i32; 3] = [0, 100, 0];
const ABOVE_CHEST: [i32; 3] = [0, 101, 0];
const EDITED_JIGSAW: [i32; 3] = [10, 100, 0];
const TEST_BLOCK: [i32; 3] = [12, 100, 0];
const UNKNOWN_GAME_RULE: [u8; 2] = [0xFF, 0x01];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), "client requests", &[(OPERATOR, operator), (ASKER, refused)])
}

fn packet(id: i32, body: &[u8]) -> Vec<u8> {
    let mut packet = vec![id as u8];
    packet.extend_from_slice(body);
    packet
}

fn identifier(name: &str) -> Vec<u8> {
    let mut bytes = vec![name.len() as u8];
    bytes.extend_from_slice(name.as_bytes());
    bytes
}

fn change_game_mode(mode: u8) -> Vec<u8> {
    packet(serverbound::CHANGE_GAME_MODE, &[mode])
}

fn change_difficulty(difficulty: u8) -> Vec<u8> {
    packet(serverbound::CHANGE_DIFFICULTY, &[difficulty])
}

fn lock_difficulty(locked: bool) -> Vec<u8> {
    packet(serverbound::LOCK_DIFFICULTY, &[u8::from(locked)])
}

fn open_tab(tab: &str) -> Vec<u8> {
    packet(serverbound::SEEN_ADVANCEMENTS, &[[OPENED_TAB].as_slice(), &identifier(tab)].concat())
}

fn pack_block_position([x, y, z]: [i32; 3]) -> i64 {
    (i64::from(x) & 0x3FF_FFFF) << 38 | (i64::from(z) & 0x3FF_FFFF) << 12 | i64::from(y) & 0xFFF
}

fn block_entity_query(transaction: u8, pos: [i32; 3]) -> Vec<u8> {
    packet(serverbound::BLOCK_ENTITY_TAG_QUERY, &[[transaction].as_slice(), &pack_block_position(pos).to_be_bytes()].concat())
}

fn string(text: &str) -> Vec<u8> {
    let mut bytes = vec![text.len() as u8];
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

fn set_game_rules(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut body = vec![entries.len() as u8];
    for (name, value) in entries {
        let rule = game_rules().iter().position(|rule| rule.name == *name).unwrap_or_else(|| panic!("no game rule {name}"));
        body.push(u8::try_from(rule).expect("game rule ids fit one varint byte"));
        body.extend(string(value));
    }
    packet(serverbound::SET_GAME_RULE, &body)
}

pub fn edit_book(slot: u8, pages: &[&str], title: Option<&str>) -> Vec<u8> {
    let mut body = vec![slot, pages.len() as u8];
    for page in pages {
        body.extend(string(page));
    }
    match title {
        Some(title) => {
            body.push(1);
            body.extend(string(title));
        }
        None => body.push(0),
    }
    packet(serverbound::EDIT_BOOK, &body)
}

fn block_position(pos: [i32; 3]) -> Vec<u8> {
    pack_block_position(pos).to_be_bytes().to_vec()
}

fn set_jigsaw(pos: [i32; 3], joint: &str) -> Vec<u8> {
    let mut body = block_position(pos);
    for name in ["minecraft:start", "minecraft:road_anchor", "minecraft:trail_ruins/tower"] {
        body.extend(identifier(name));
    }
    body.extend(string("minecraft:stone"));
    body.extend(string(joint));
    body.extend([2, 3]);
    packet(serverbound::SET_JIGSAW_BLOCK, &body)
}

fn generate_jigsaw(pos: [i32; 3], levels: u8, keep_jigsaws: bool) -> Vec<u8> {
    let mut body = block_position(pos);
    body.extend([levels, u8::from(keep_jigsaws)]);
    packet(serverbound::JIGSAW_GENERATE, &body)
}

fn set_test_block(pos: [i32; 3], mode: u8, message: &str) -> Vec<u8> {
    let mut body = block_position(pos);
    body.push(mode);
    body.extend(string(message));
    packet(serverbound::SET_TEST_BLOCK, &body)
}

fn operator(session: &mut Session) {
    session.step("switch to creative", &[change_game_mode(CREATIVE)], STEP);
    session.step("switch to the same mode", &[change_game_mode(CREATIVE)], STEP);
    session.step("switch to spectator", &[change_game_mode(SPECTATOR)], STEP);
    session.step("switch to an unknown mode", &[change_game_mode(UNKNOWN_MODE)], STEP);
    session.step("switch to adventure", &[change_game_mode(ADVENTURE)], STEP);
    session.step("switch back to survival", &[change_game_mode(SURVIVAL)], STEP);
    session.step("set hard difficulty", &[change_difficulty(HARD)], STEP);
    session.step("set a wrapped difficulty", &[change_difficulty(WRAPPED_NORMAL)], STEP);
    session.step("lock the difficulty", &[lock_difficulty(true)], STEP);
    session.step("change a locked difficulty", &[change_difficulty(EASY)], STEP);
    session.step("unlock the difficulty", &[lock_difficulty(false)], STEP);
    session.step("change recipe book settings", &[packet(serverbound::RECIPE_BOOK_CHANGE_SETTINGS, &[CRAFTING_BOOK, 1, 1])], STEP);
    session.step("see a recipe", &[packet(serverbound::RECIPE_BOOK_SEEN_RECIPE, &[0])], STEP);
    session.step("open a root tab", &[open_tab("minecraft:story/root")], STEP);
    session.step("open the same tab", &[open_tab("minecraft:story/root")], STEP);
    session.step("open a child advancement", &[open_tab("minecraft:story/mine_stone")], STEP);
    session.step("open an unknown tab", &[open_tab("minecraft:story/nothing")], STEP);
    session.step("close the screen", &[packet(serverbound::SEEN_ADVANCEMENTS, &[CLOSED_SCREEN])], STEP);
    run(session, &["setblock 0 100 0 minecraft:chest[facing=east]"]);
    session.step("query a chest", &[block_entity_query(1, CHEST)], STEP);
    session.step("query air", &[block_entity_query(2, ABOVE_CHEST)], STEP);
    session.step(
        "set game rules",
        &[set_game_rules(&[
            ("keep_inventory", "true"),
            ("random_tick_speed", "fast"),
            ("random_tick_speed", "5"),
            ("random_tick_speed", "5 "),
        ])],
        STEP,
    );
    run(session, &["item replace entity @s hotbar.0 with minecraft:writable_book", "item replace entity @s hotbar.1 with minecraft:writable_book"]);
    session.step("write a book", &[edit_book(0, &["Hello", "World"], None)], STEP);
    session.step("sign a book", &[edit_book(1, &["The end"], Some("My Book"))], STEP);
    session.step("write outside the hotbar", &[edit_book(9, &["Lost"], None)], STEP);
    session.step("write on air", &[edit_book(5, &["Nothing"], None)], STEP);
    session.step("edit a jigsaw outside creative", &[set_jigsaw(EDITED_JIGSAW, "rollable")], STEP);
    session.step("switch to creative for blocks", &[change_game_mode(CREATIVE)], STEP);
    run(
        session,
        &[
            "setblock 10 100 0 minecraft:jigsaw[orientation=north_up]",
            "setblock 12 100 0 minecraft:test_block[mode=start]",
        ],
    );
    session.step("edit a jigsaw", &[set_jigsaw(EDITED_JIGSAW, "rollable")], STEP);
    session.step("edit a jigsaw with an unknown joint", &[set_jigsaw(EDITED_JIGSAW, "twisted")], STEP);
    session.step("edit a missing jigsaw", &[set_jigsaw(ABOVE_CHEST, "rollable")], STEP);
    session.step("edit a test block", &[set_test_block(TEST_BLOCK, 3, "hello")], STEP);
    session.step("edit a test block with an unknown mode", &[set_test_block(TEST_BLOCK, 9, "again")], STEP);
    session.step("generate from a missing jigsaw", &[generate_jigsaw(ABOVE_CHEST, 2, false)], STEP);
    session.step("set an unknown game rule", &[packet(serverbound::SET_GAME_RULE, &[[1].as_slice(), &UNKNOWN_GAME_RULE, &string("1")].concat())], STEP);
}

fn refused(session: &mut Session) {
    session.step("switch without permission", &[change_game_mode(CREATIVE)], STEP);
    session.step("change difficulty without permission", &[change_difficulty(EASY)], STEP);
    session.step("lock without permission", &[lock_difficulty(true)], STEP);
    session.step("query without permission", &[block_entity_query(3, CHEST)], STEP);
    session.step("set a game rule without permission", &[set_game_rules(&[("keep_inventory", "false")])], STEP);
    session.step("answer a ping that was never sent", &[packet(serverbound::PONG, &[0, 0, 0, 7])], STEP);
    session.step("send a brand while playing", &[packet(serverbound::CUSTOM_PAYLOAD, &[identifier("minecraft:brand"), string("other")].concat())], STEP);
    session.step("send an unknown payload", &[packet(serverbound::CUSTOM_PAYLOAD, &[identifier("calcite:note"), vec![1, 2, 3]].concat())], STEP);
    session.step("click a custom action without a payload", &[packet(serverbound::CUSTOM_CLICK_ACTION, &[identifier("calcite:empty"), vec![1, 0]].concat())], STEP);
    session.step("click a custom action with a payload", &[packet(serverbound::CUSTOM_CLICK_ACTION, &[identifier("calcite:hello"), vec![5, 8, 0, 2, b'h', b'i']].concat())], STEP);
    session.step("send an oversized payload", &[packet(serverbound::CUSTOM_PAYLOAD, &[identifier("calcite:big"), vec![0; 32_768]].concat())], STEP);
}
