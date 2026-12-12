use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play::ItemAction;

use super::combat::REMOVED_EFFECT;
use super::interaction::{MAIN_HAND, Sequence, select, single};
use super::party::{Party, compare_parties};
use super::using::DINER;

pub const GLUTTON: &str = "Glutton";
pub const SETUP: &[&str] = &["gamerule natural_health_regeneration false"];
const FACING: [f32; 2] = [0.0, 30.0];
const MEAL: Duration = Duration::from_millis(2500);
const USE_FINISHED: &str = "09";
const RANDOM_VOLUME_SOUNDS: [&str; 1] = ["minecraft:entity.generic.eat"];

pub fn random_volume(event: &str) -> bool {
    RANDOM_VOLUME_SOUNDS.contains(&event)
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "consuming", feast)
}

fn eat(party: &mut Party<'_>, glutton: &Sequence, label: &str) {
    party.step_awaiting(GLUTTON, label, &[glutton.use_item(MAIN_HAND, FACING)], finishes);
}

fn wears_off(entry: &str) -> bool {
    entry.starts_with(REMOVED_EFFECT)
}

pub fn finishes(entry: &str) -> bool {
    entry.strip_prefix(&format!("{:02x} entity ", play_out::ENTITY_EVENT)) == Some(USE_FINISHED)
}

fn feast(party: &mut Party<'_>) {
    let glutton = Sequence::default();
    party.join(GLUTTON);
    party.join(DINER);
    eat(party, &glutton, "eats bread");
    party.leave(DINER);
    eat(party, &glutton, "eats more bread");
    eat(party, &glutton, "eats bread while full enough");
    party.step(GLUTTON, "starts on the last bread", &[glutton.use_item(MAIN_HAND, FACING)]);
    party.step(GLUTTON, "stops eating", &[single(ItemAction::ReleaseUseItem)]);
    party.step(GLUTTON, "takes the golden apple", &[select(1)]);
    eat(party, &glutton, "eats the golden apple");
    party.step_awaiting(GLUTTON, "heals until the regeneration wears off", &[], wears_off);
    party.step(GLUTTON, "takes honey", &[select(2)]);
    eat(party, &glutton, "drinks honey");
    party.step(GLUTTON, "takes milk", &[select(3)]);
    eat(party, &glutton, "drinks milk");
    party.step(GLUTTON, "takes a potion", &[select(4)]);
    eat(party, &glutton, "drinks the potion");
    party.step(GLUTTON, "takes the ominous bottles", &[select(6)]);
    eat(party, &glutton, "drinks an ominous bottle");
    party.step(GLUTTON, "takes more milk", &[select(5)]);
    eat(party, &glutton, "drinks more milk");
    party.step(GLUTTON, "takes snacks", &[select(7)]);
    party.step(GLUTTON, "snacks", &[glutton.use_item(MAIN_HAND, FACING)]);
    party.step(GLUTTON, "snacks during the cooldown", &[glutton.use_item(MAIN_HAND, FACING)]);
    party.step_for(GLUTTON, "waits out the cooldown", &[], MEAL);
    party.step(GLUTTON, "snacks again", &[glutton.use_item(MAIN_HAND, FACING)]);
    party.step(GLUTTON, "starts on the stew", &[select(8), glutton.use_item(MAIN_HAND, FACING)]);
    party.step(GLUTTON, "switches away from the stew", &[select(0)]);
    party.step_awaiting(GLUTTON, "goes back to the stew", &[select(8), glutton.use_item(MAIN_HAND, FACING)], finishes);
    party.step_awaiting(GLUTTON, "sees in the dark until the stew wears off", &[], wears_off);
    party.leave(GLUTTON);
}
