use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, MovePlayer};

use super::commands::{run, step_ticks_in_phase};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::stepping::synced_step;

pub const GROUP: &str = "lucky-catch";

const STAND: [f64; 3] = [8.5, -60.0, 8.5];
const SOUTH: [f32; 2] = [0.0, 0.0];
const SETTLE: Duration = Duration::from_millis(1500);
const BITE_STEPS: &[u64] = &[100, 100, 88];
const LANDING_TICKS: u64 = 30;
const SCENE: &[&str] = &[
    "tp @s 8.5 -60 8.5 0 0",
    "gamemode survival",
    "fill 3 -63 12 14 -61 26 minecraft:water",
    r#"item replace entity @s weapon.mainhand with fishing_rod[enchantments={"minecraft:luck_of_the_sea":3}]"#,
    "attribute @s luck base set 50",
    "tick freeze",
];
const LOOKS: &[&str] = &["data get entity @s Inventory", "data get entity @s XpTotal", "execute if entity @e[type=fishing_bobber]"];
const CLEAR: &[&str] = &["kill @e[type=item]", "kill @e[type=experience_orb]", "kill @e[type=fishing_bobber]", "attribute @s luck base reset", "tick unfreeze"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, fish)])
}

fn fish(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SCENE);
    let stand = MovePlayer { position: Some(STAND), rotation: None, on_ground: true, horizontal_collision: false };
    session.step("stands still", &[play::move_player(&stand), play::client_tick_end()], SETTLE);
    let hand = Sequence::default();
    let cast = synced_step(session, "casts into the pool", &[hand.use_item(MAIN_HAND, SOUTH)], SETTLE);
    for &ticks in BITE_STEPS {
        step_ticks_in_phase(session, cast, ticks);
    }
    let reeled = synced_step(session, "reels in", &[hand.use_item(MAIN_HAND, SOUTH)], SETTLE);
    step_ticks_in_phase(session, reeled, LANDING_TICKS);
    run(session, LOOKS);
    run(session, CLEAR);
}
