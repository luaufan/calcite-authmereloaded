use std::net::SocketAddr;
use std::ops::RangeInclusive;
use std::time::Duration;

use calcite_data::Direction;

use super::combat::command;
use super::end_travel;
use super::gateways;
use super::igniting::STOKER;
use super::interaction::{MAIN_HAND, Sequence, select};
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::moving;

pub const GROUP: &str = "portals";
pub const VIEW_DISTANCE: u8 = 2;
const END_ARENA: RangeInclusive<i32> = -9..=9;
const VOID_VIEW_X: RangeInclusive<i32> = -8..=-4;
const VOID_VIEW_Z: RangeInclusive<i32> = 1..=5;
pub const SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule fire_spread_radius_around_player 0",
    "execute in minecraft:the_end run forceload add -144 -144 159 -1",
    "execute in minecraft:the_end run forceload add -144 0 159 159",
];

const AWAY: &str = "tp @s -96.5 -60 0.5";
const FRAMES: [&str; 12] = [
    "fill -1 -60 4 2 -56 4 obsidian",
    "fill 0 -59 4 1 -57 4 air",
    "fill 4 -60 -1 4 -56 2 obsidian",
    "fill 4 -59 0 4 -57 1 air",
    "fill -4 -60 -1 -4 -55 3 obsidian",
    "fill -4 -59 0 -4 -56 2 air",
    "fill -1 -60 -4 2 -56 -4 obsidian",
    "fill 0 -59 -4 1 -57 -4 air",
    "setblock 1 -56 -4 stone",
    "fill 2 -60 7 5 -56 7 obsidian",
    "fill 3 -59 7 4 -57 7 air",
    "setblock 3 -60 7 soul_sand",
];
const FIRE_TICKS_PASS: Duration = Duration::from_secs(3);
const ARRIVAL: Duration = Duration::from_secs(3);
const BESIDE_PORTAL: [f64; 3] = [-2.5, -60.0, 1.5];
const IN_PORTAL: [f64; 3] = [-3.5, -59.0, 1.5];
const NETHER_ARRIVAL: [f64; 3] = [11.5, 34.0, 4.0];
const BESIDE_NETHER_PORTAL: [f64; 3] = [12.5, 34.0, 4.0];
const COOLDOWN_PASS: Duration = Duration::from_secs(1);
const KNOWN_BIOME: &str = "advancement grant Stoker only minecraft:nether/explore_nether minecraft:nether_wastes";
const FLINT: i16 = 0;
const CHARGE: i16 = 1;
const SIDE_MIDDLE: [f32; 3] = [0.5, 0.5, 1.0];

pub fn unsettled_end_light(dimension: &str, x: i32, z: i32) -> bool {
    let beyond_arena = !(END_ARENA.contains(&x) && END_ARENA.contains(&z));
    let in_void_view = VOID_VIEW_X.contains(&x) && VOID_VIEW_Z.contains(&z);
    dimension.ends_with("the_end") && (beyond_arena || in_void_view)
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, play)
}

fn play(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.confirm_teleports(OPERATOR);
    party.skip_unsettled_end_light(OPERATOR);
    command(party, OPERATOR, &["setworldspawn -100 -60 -100"]);
    for line in FRAMES {
        command(party, OPERATOR, &[line]);
    }
    command(party, OPERATOR, &[AWAY]);
    party.join(STOKER);
    party.confirm_teleports(STOKER);
    party.skip_unsettled_end_light(STOKER);
    command(party, OPERATOR, &[KNOWN_BIOME]);
    light(party);
    travel(party);
    gateways::travel(party);
    end_travel::travel(party);
    gateways::to_new_island(party);
    party.leave(STOKER);
    party.leave(OPERATOR);
}

fn light(party: &mut Party<'_>) {
    let stoker = Sequence::default();
    party.step(STOKER, "lights a frame across its facing", &[select(FLINT), stoker.place_on_top([0, -60, 4])]);
    party.step(STOKER, "lights a frame along its facing", &[stoker.place_on_top([4, -60, 0])]);
    party.step(STOKER, "lights a frame from its post", &[stoker.click(MAIN_HAND, [-4, -57, -1], Direction::South, SIDE_MIDDLE)]);
    party.step(STOKER, "lights fire in a frame without a top", &[stoker.place_on_top([0, -60, -4])]);
    party.step(STOKER, "throws a fire charge into a frame on soul sand", &[select(CHARGE), stoker.place_on_top([3, -60, 7])]);
    party.step(STOKER, "lights an already lit frame", &[select(FLINT), stoker.place_on_top([1, -60, 4])]);
    command(party, OPERATOR, &["setblock 2 -58 4 air"]);
    command(party, OPERATOR, &["setblock 4 -56 1 stone"]);
    command(party, OPERATOR, &["setblock 0 -59 -4 air"]);
    party.step_for(OPERATOR, "waits out the fire's pending tick", &[], FIRE_TICKS_PASS);
}

fn travel(party: &mut Party<'_>) {
    party.step(STOKER, "walks up to the tall portal", &moving(Some(BESIDE_PORTAL), None, true));
    party.step_for(STOKER, "steps into the portal", &moving(Some(IN_PORTAL), None, true), ARRIVAL);
    party.step_for(STOKER, "steps out of the Nether portal", &moving(Some(BESIDE_NETHER_PORTAL), None, true), COOLDOWN_PASS);
    party.step_for(STOKER, "steps back into the Nether portal", &moving(Some(NETHER_ARRIVAL), None, true), ARRIVAL);
}
