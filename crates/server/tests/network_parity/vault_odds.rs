use std::net::SocketAddr;

use super::commands::{run, step_ticks_at_once};
use super::interaction::Sequence;
use super::join::Session;
use super::placement::{CLEAR, KILL_DROPS, SETUP, hold};
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "vault-odds";
const OMINOUS: [i32; 3] = [0, -60, 3];
const DIAMOND: [i32; 3] = [2, -60, 3];
const BUILD: &[&str] = &[
    "gamemode survival",
    "tick freeze",
    r#"setblock 0 -60 3 vault[facing=north,ominous=true]{config:{override_loot_table_to_display:"minecraft:blocks/dirt",loot_table:"minecraft:blocks/dirt"}}"#,
    r#"setblock 2 -60 3 vault[facing=north]{config:{override_loot_table_to_display:"minecraft:blocks/dirt",loot_table:"minecraft:blocks/dirt",key_item:{id:"minecraft:diamond"},activation_range:4.0d,deactivation_range:4.2d}}"#,
];
const ACTIVATION_TICKS: u64 = 40;
const FAIL_GAP_TICKS: u64 = 20;
const EJECTION_TICKS: u64 = 200;
const CHECKS: &[&str] = &[
    "data get block 0 -60 3 server_data.rewarded_players",
    "data get block 0 -60 3 server_data.items_to_eject",
    "data get block 0 -60 3 server_data.total_ejections_needed",
    "data get block 0 -60 3 shared_data",
    "data get block 2 -60 3 server_data.rewarded_players",
    "data get block 2 -60 3 server_data.items_to_eject",
    "data get block 2 -60 3 server_data.total_ejections_needed",
    "data get block 2 -60 3 shared_data",
    "data get entity @s SelectedItem",
];
const STATES: &[&str] = &[
    "execute if block 0 -60 3 vault[vault_state=active]",
    "execute if block 2 -60 3 vault[vault_state=inactive]",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, odd_vaults)])
}

fn odd_vaults(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, SETUP);
    run(session, BUILD);
    step_ticks_at_once(session, ACTIVATION_TICKS);
    hold(session, "trial_key 2");
    session.step("offers a plain key to an ominous vault", &[hand.place_on_top(OMINOUS)], STEP);
    session.step("offers it again at once", &[hand.place_on_top(OMINOUS)], STEP);
    step_ticks_at_once(session, FAIL_GAP_TICKS);
    session.step("offers it again later", &[hand.place_on_top(OMINOUS)], STEP);
    session.step("offers a plain key to the diamond vault", &[hand.place_on_top(DIAMOND)], STEP);
    hold(session, "ominous_trial_key");
    session.step("unlocks the ominous vault", &[hand.place_on_top(OMINOUS)], STEP);
    hold(session, "diamond 3");
    session.step("unlocks the diamond vault", &[hand.place_on_top(DIAMOND)], STEP);
    step_ticks_at_once(session, EJECTION_TICKS);
    run(session, CHECKS);
    run(session, &["tp @s -1.5 -60 0.5"]);
    step_ticks_at_once(session, ACTIVATION_TICKS);
    run(session, STATES);
    run(session, &[KILL_DROPS, CLEAR, "tick unfreeze", "gamemode creative"]);
}
