use std::net::SocketAddr;

use super::combat::{MEDIC, OPERATOR_STOPS, WATCHER_STOPS, command, creep};
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::short_view;

pub const GROUP: &str = "locator-rule";
const TOGGLES: &[&str] = &["gamerule locator_bar false", "gamerule locator_bar false", "gamerule locator_bar true", "gamerule locator_bar true"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, toggle)
}

fn toggle(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    party.step(OPERATOR, "shortens view", &[short_view()]);
    creep(party, OPERATOR, &OPERATOR_STOPS);
    party.join(MEDIC);
    party.step(MEDIC, "shortens view", &[short_view()]);
    creep(party, MEDIC, &WATCHER_STOPS);
    for line in TOGGLES {
        command(party, OPERATOR, &[line]);
    }
}
