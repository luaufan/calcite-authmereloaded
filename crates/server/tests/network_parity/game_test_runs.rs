use std::net::SocketAddr;

use calcite_protocol::play::{self, TestInstanceAction};

use super::commands::{run, step_ticks_at_once, suggest};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "game-test-runs";

const INIT: i32 = 0;
const QUERY: i32 = 1;
const RESET: i32 = 3;
const SAVE: i32 = 4;
const EXPORT: i32 = 5;
const RUN: i32 = 6;
const RUN_TICKS: u64 = 6;

const FUNCTION_RUNS: &[(&str, u64)] = &[
    ("test run always_pass", RUN_TICKS),
    ("test run sharp:nowhere", 0),
    ("test runfailed", 0),
    ("test run sharp:broken", RUN_TICKS),
    ("test runfailed", RUN_TICKS),
    ("test runfailed true 1 false 0 3", RUN_TICKS),
    ("test run always_pass 3", 16),
    ("test run always_pass 0 true", 12),
    ("test stop", 2),
    ("test run sharp:broken 2 true", 12),
    ("test run sharp:flaky", 20),
    ("test run sharp:weathered", 8),
    ("test run sharp:inline", RUN_TICKS),
    ("test runmultiple always_pass 2", RUN_TICKS),
    ("test runmultiple always_pass 0", 0),
    ("test run always_pass 1 false 4", 0),
    ("test run sharp:b* 1 false 1 2", RUN_TICKS),
    ("test run always_pass 1 false 3", RUN_TICKS),
    ("test clearall", 0),
];

struct BlockTest {
    name: &'static str,
    x: i32,
    blocks: &'static [(i32, i32, &'static str)],
}

const BLOCK_TESTS: &[BlockTest] = &[
    BlockTest { name: "pass", x: 40, blocks: &[(0, 1, "test_block[mode=start]"), (1, 1, "test_block[mode=accept]")] },
    BlockTest {
        name: "fail",
        x: 60,
        blocks: &[(0, 1, "test_block[mode=start]"), (1, 1, r#"test_block[mode=fail]{mode:"fail",message:"boom"}"#), (2, 1, "test_block[mode=accept]")],
    },
    BlockTest {
        name: "slow",
        x: 80,
        blocks: &[
            (0, 1, "test_block[mode=start]"),
            (1, 1, "test_block[mode=accept]"),
            (0, 2, r#"test_block[mode=log]{mode:"log",message:"logged"}"#),
        ],
    },
    BlockTest { name: "timeout", x: 100, blocks: &[(0, 1, "test_block[mode=start]"), (2, 1, "test_block[mode=accept]")] },
    BlockTest { name: "nostart", x: 120, blocks: &[(1, 1, "test_block[mode=accept]")] },
];

const AFTER_BLOCKS: &[(&str, u64)] = &[
    ("tp @s 60.5 -60 8.5", 0),
    ("test resetclosest", 0),
    ("data get block 60 -60 11", 0),
    ("tp @s 80.5 -60 8.5", 0),
    ("test runthese", 12),
    ("data get block 100 -60 11", 0),
    ("data get block 60 -60 11", 0),
    ("test runthese 2", 24),
];

const PLACES: &[&str] = &[
    "tp @s 30.5 -60 -15.5",
    "place template minecraft:nope",
    "place template sharp:pass 10 -60 -20",
    "place template sharp:pass 20 -60 -20 clockwise_90 front_back",
    "place template sharp:pass 30 -60 -20 none none 0.5 12345",
    "place template sharp:pass 40 -60 -20 180 left_right 1 0 strict",
    "place template minecraft:empty 50 -60 -20",
    "place template sharp:pass 10 -60 -20 sideways",
    "place template sharp:pass 5000 -60 5000",
    "execute if block 10 -59 -20 test_block[mode=start]",
    "execute if block 22 -59 -20 test_block[mode=start]",
    "execute if block 41 -59 -20 test_block[mode=accept]",
    "fill 8 -61 -24 60 -50 -12 air",
    "fill 8 -61 -24 60 -61 -12 grass_block",
];
const PLACE_SUGGESTIONS: &[&str] = &["/place template sharp:", "/place template sharp:pass 1 2 3 c", "/place template sharp:pass 1 2 3 none f", "/test run ", "/test run sharp:p", "/test locate "];

const BROKEN: &[i32] = &[40, 100];
const CLEAN: &[&str] = &["test clearall", "tp @s 8.5 -60 8.5 0 0", "test verify always_pass"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, game_test_runs)])
}

fn action(pos: [i32; 3], kind: i32, test: &str, size: [i32; 3]) -> TestInstanceAction {
    TestInstanceAction {
        pos,
        action: kind,
        test: (!test.is_empty()).then(|| test.to_owned()),
        size,
        rotation: 0,
        ignore_entities: false,
        status: 0,
        error_message: None,
    }
}

fn send(session: &mut Session, label: &str, action: &TestInstanceAction) {
    session.step(label, &[play::test_instance_block_action(action)], STEP);
}

fn runs(session: &mut Session, commands: &[(&str, u64)]) {
    for &(command, ticks) in commands {
        run(session, &[command]);
        if ticks > 0 {
            step_ticks_at_once(session, ticks);
        }
    }
}

fn build(session: &mut Session, test: &BlockTest) {
    let x = test.x;
    let id = format!("sharp:{}", test.name);
    run(session, &[&format!("tp @s {x}.5 -60 8.5 0 0"), &format!("test create {id} 3 3 1")]);
    for &(dx, dy, block) in test.blocks {
        run(session, &[&format!("setblock {} {} 12 {block}", x + dx, -59 + dy)]);
    }
    send(session, &format!("saves {id}"), &action([x, -60, 11], SAVE, &id, [3, 3, 1]));
    run(session, &["test runclosest"]);
    step_ticks_at_once(session, 12);
    run(session, &[&format!("data get block {x} -60 11")]);
}

fn game_test_runs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, &["tp @s 8.5 -60 8.5 0 0", "tick freeze"]);
    runs(session, FUNCTION_RUNS);
    for test in BLOCK_TESTS {
        build(session, test);
    }
    run(session, &["tp @s 40.5 -60 8.5"]);
    send(session, "queries a test", &action([40, -60, 11], QUERY, "sharp:pass", [3, 3, 1]));
    send(session, "queries a function test", &action([40, -60, 11], QUERY, "sharp:broken", [3, 3, 1]));
    send(session, "initializes an unknown test", &action([40, -60, 11], INIT, "sharp:unknown", [3, 3, 1]));
    send(session, "exports a test", &action([40, -60, 11], EXPORT, "sharp:pass", [3, 3, 1]));
    send(session, "resets a test", &action([60, -60, 11], RESET, "sharp:fail", [3, 3, 1]));
    send(session, "runs a test", &action([80, -60, 11], RUN, "sharp:slow", [3, 3, 1]));
    step_ticks_at_once(session, 12);
    send(session, "runs an undefined test", &action([100, -60, 11], RUN, "", [3, 3, 1]));
    send(session, "saves an undefined test", &action([100, -60, 11], SAVE, "", [3, 3, 1]));
    send(session, "runs a test without a structure", &action([100, -60, 11], RUN, "sharp:nowhere", [3, 3, 1]));
    send(session, "restores a test", &action([100, -60, 11], SAVE, "sharp:timeout", [3, 3, 1]));
    runs(session, AFTER_BLOCKS);
    run(session, PLACES);
    suggest(session, PLACE_SUGGESTIONS);
    for &x in BROKEN {
        run(session, &[&format!("tp @s {x}.5 -60 8.5 0 0"), "test runclosest"]);
        step_ticks_at_once(session, 1);
        run(session, &[&format!("setblock {x} -60 11 air")]);
        step_ticks_at_once(session, 12);
        run(session, &[&format!("data get block {x} -60 11"), "test pos"]);
    }
    run(session, CLEAN);
    step_ticks_at_once(session, 24);
    run(session, &["test clearall", "tick unfreeze"]);
}
