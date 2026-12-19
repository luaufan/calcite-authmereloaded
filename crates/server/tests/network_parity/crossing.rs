use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::ClickInput::Pickup;

use super::clicks::{Click, click, clicks};
use super::combat::command;
use super::commands::suggest;
use super::igniting::STOKER;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::WATCHER;

pub const GROUP: &str = "crossing";
pub const SETUP: &[&str] = &["gamerule random_tick_speed 0", "gamerule fire_spread_radius_around_player 0", "gamerule locator_bar false"];

const ITEMS: [&str; 2] = ["item replace entity Stoker inventory.0 with stick 4", "item replace entity Stoker inventory.1 with stone 2"];
const SPECTATE: [&str; 2] = ["gamemode spectator Watcher", "spectate Stoker Watcher"];
const KNOWN_BIOME: [&str; 2] = [
    "advancement grant Stoker only minecraft:nether/explore_nether minecraft:nether_wastes",
    "advancement grant Watcher only minecraft:nether/explore_nether minecraft:nether_wastes",
];
const GRID: &[Click] = &[
    click("takes the sticks", 9, 0, Pickup, &[(9, "")], "stick 4"),
    click("puts them in the grid", 1, 0, Pickup, &[(1, "stick 4")], ""),
    click("takes the stone", 10, 0, Pickup, &[(10, "")], "stone 2"),
];
const NETHER_LOADED: &str = "execute in minecraft:the_nether run forceload add 0 0";
const TO_NETHER: &str = "execute in minecraft:the_nether run tp Stoker 0.5 128 0.5";
const PIGS: &str = "summon pig -94.5 -60 2.5 {NoAI:1b,Silent:1b,UUID:[I;1,2,3,4],Tags:[\"vehicle\"],Passengers:[{id:\"minecraft:pig\",NoAI:1b,Silent:1b,UUID:[I;5,6,7,8]}]}";
const PIGS_TO_NETHER: &str = "execute in minecraft:the_nether run tp @e[type=pig,tag=vehicle] 2.5 128 2.5";
const AWAY: &str = "tp @s -96.5 -60 0.5";
const FOREIGN_BLAST: [&str; 3] = [
    "fill -94 -61 -7 -79 -61 8 obsidian",
    r#"summon pig -86.5 -60 2.5 {NoAI:1b,Silent:1b,Health:1f,DeathLootTable:"minecraft:empty",UUID:[I;9,9,9,9]}"#,
    "summon tnt -86.5 -60 0.5 {fuse:1s,owner:[I;1,2,3,4]}",
];
const BLAST: Duration = Duration::from_secs(2);
const HOME: &str = "execute in minecraft:overworld run tp Stoker 0.5 -60 0.5";
const ARRIVAL: Duration = Duration::from_secs(3);
const MARKS: [&str; 5] = [
    "tag Stoker add stoked",
    "tag Watcher add watching",
    "attribute Stoker minecraft:scale modifier add sharp:stoked 0.1 add_value",
    "scoreboard objectives add stoker_trigger trigger",
    "scoreboard players enable Stoker stoker_trigger",
];
const SPLIT_SUGGESTIONS: [&str; 3] = [
    "tag @a[limit=1,name=!Operator] remove ",
    "attribute @a[limit=1,name=!Operator] minecraft:scale modifier remove ",
    "scoreboard players enable @a[limit=1,name=!Operator] ",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, play)
}

fn play(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.confirm_teleports(OPERATOR);
    command(party, OPERATOR, &[AWAY]);
    party.join(STOKER);
    party.confirm_teleports(STOKER);
    party.join(WATCHER);
    party.confirm_teleports(WATCHER);
    for line in KNOWN_BIOME {
        command(party, OPERATOR, &[line]);
    }
    for line in SPECTATE {
        command(party, OPERATOR, &[line]);
    }
    for line in ITEMS {
        command(party, OPERATOR, &[line]);
    }
    clicks(party.session(STOKER), GRID);
    for line in MARKS {
        command(party, OPERATOR, &[line]);
    }
    command(party, OPERATOR, &[NETHER_LOADED]);
    party.step_for(OPERATOR, "waits for the Nether chunk", &[], ARRIVAL);
    party.session(WATCHER).transcript.confirm_on_chunk = Some((0, 0));
    command(party, OPERATOR, &[TO_NETHER]);
    party.step_for(STOKER, "arrives in the Nether", &[], ARRIVAL);
    suggest(party.session(OPERATOR), &SPLIT_SUGGESTIONS);
    command(party, OPERATOR, &[PIGS]);
    command(party, OPERATOR, &[PIGS_TO_NETHER]);
    for line in FOREIGN_BLAST {
        command(party, OPERATOR, &[line]);
    }
    party.step_for(OPERATOR, "watches a pig die to TNT lit by the pig in the Nether", &[], BLAST);
    command(party, OPERATOR, &[HOME]);
    party.step_for(STOKER, "comes home", &[], ARRIVAL);
    party.leave(WATCHER);
    party.leave(STOKER);
    party.leave(OPERATOR);
}
