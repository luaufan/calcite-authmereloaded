use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, ItemAction, MovePlayer};

use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "infinite-ammo";
const STAND: [f64; 3] = [0.5625, -60.0, 0.5625];
const SETTLE: Duration = Duration::from_millis(1500);
const CHARGE: Duration = Duration::from_millis(2500);
const DOWN: [f32; 2] = [-90.0, 90.0];
const SCENE: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "tp @s 0.5625 -60 0.5625 -90 0",
    "fill -6 -61 -6 14 -61 6 stone",
    r#"item replace entity @s weapon.mainhand with bow[enchantments={"minecraft:infinity":1}]"#,
    "item replace entity @s hotbar.1 with arrow 1",
    r#"item replace entity @s hotbar.2 with crossbow[enchantments={"minecraft:infinity":1}]"#,
];
const AMMO: &[(&str, &str)] = &[
    (
        "swaps the arrow for a tipped arrow",
        r#"item replace entity @s hotbar.1 with tipped_arrow[potion_contents={potion:"minecraft:poison"}] 1"#,
    ),
    ("swaps it for a spectral arrow", "item replace entity @s hotbar.1 with spectral_arrow 1"),
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, shoot)])
}

fn shoot(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in SCENE {
        session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
    }
    let stand = MovePlayer { position: Some(STAND), rotation: None, on_ground: true, horizontal_collision: false };
    session.step("stands still", &[play::move_player(&stand), play::client_tick_end()], SETTLE);
    let hand = Sequence::default();
    session.step("draws the infinity bow at its feet", &[hand.use_item(MAIN_HAND, DOWN)], SETTLE);
    session.step("looses a free arrow it cannot pick up", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    for (label, command) in AMMO {
        session.step(label, &[play::chat_command(command)], SETTLE);
        session.step("draws the infinity bow again", &[hand.use_item(MAIN_HAND, DOWN)], SETTLE);
        session.step("looses the arrow it uses up and picks it back up", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    }
    session.step("kills the arrows on the floor", &[play::chat_command("kill @e[type=!player]")], SETTLE);
    session.step("puts a plain arrow back", &[play::chat_command("item replace entity @s hotbar.1 with arrow 1")], SETTLE);
    session.step("takes the infinity crossbow", &[play::set_carried_item(2)], SETTLE);
    session.step("starts loading it", &[hand.use_item(MAIN_HAND, DOWN)], CHARGE);
    session.step("lets go of it loaded with a free arrow", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    session.step("shoots the free arrow at its feet", &[hand.use_item(MAIN_HAND, DOWN)], SETTLE);
    session.step("clears its arrows", &[play::chat_command("clear @s #minecraft:arrows")], SETTLE);
    session.step("takes the infinity bow with no arrows", &[play::set_carried_item(0)], SETTLE);
    session.step("tries to draw it", &[hand.use_item(MAIN_HAND, DOWN)], SETTLE);
    session.step("lets go", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    session.step("kills the arrows left on the floor", &[play::chat_command("kill @e[type=!player]")], SETTLE);
}
