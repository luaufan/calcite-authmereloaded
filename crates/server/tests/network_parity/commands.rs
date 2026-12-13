use std::time::Duration;
use std::net::SocketAddr;

use calcite_protocol::play;

use super::join::Session;
use super::stepping::{self, step_ticks_at_sync, synced_step};
use super::players::OPERATOR;
use super::scenario::{Script, compare_scenarios};
use super::waits::{CHUNK_SAVE_INTERVAL, KICK as KICK_WAIT, STEP};

pub const ASKER: &str = "Asker";
pub const COMMANDER: &str = "Commander";
const SPAM_COMMANDS: usize = 25;
const LONG_SUGGESTION: usize = 300;
pub const CONSOLE: &[&str] = &[
    "time pause",
    "time set 0",
    "time of minecraft:the_end pause",
    "time of minecraft:the_end set 0",
    "list",
    "/list uuids",
    "help list",
    "help nonexistent",
    "nonexistent",
    "list extra",
    "gamerule max_command_forks -1",
    "gamerule respawn_radius",
    "gamerule minecraft:respawn_radius 5",
    "gamerule respawn_radius 5",
    "time query unknown",
    "time of minecraft:the_nether query time",
    "weather rain 5x",
    "spawnpoint",
    "tp 0 0 0",
    "worldborder get",
    "worldborder warning distance 7",
    "transfer example.com",
    "random roll 1..6 minecraft:console",
    "random value 1..2 minecraft:console",
    "playsound minecraft:entity.player.levelup",
    "help",
    "seed",
    "version",
    "difficulty",
    "save-off",
    "save-off",
    "save-on",
    "save-on",
    "save-all",
    "setidletimeout 0",
    "gamemode creative",
    "gamemode creative @a",
    "gamemode creative @e",
    "defaultgamemode adventure",
    "defaultgamemode survival",
    "kick @a",
    "say Hello from the console",
    "me waves at everyone",
    "msg Nobody hi",
    "teammsg hi",
    "op Somebody",
    "deop Somebody",
    "ban Somebody Console reason",
    "banlist players",
    "pardon Somebody",
    "whitelist list",
    "ban-ip 10.0.0.1",
    "pardon-ip 10.0.0.1",
    "execute as @a run say nobody",
    "execute if entity @a",
    "execute unless entity @a",
    "execute positioned 1 2 3 run say here",
    "execute run teammsg hi",
    "execute in minecraft:the_nether run time query daytime",
    "execute store result storage test:console v int 1 run seed",
    "data get storage test:console",
    "scoreboard players list",
    "scoreboard players list Dave",
    "scoreboard objectives list",
    "trigger trig",
    "scoreboard players set Console o3 9",
    "execute if score Dave o3 matches 2",
    "setworldspawn 4 -50 6",
    "setworldspawn ~1 ~ ~",
    "kick Nobody too long aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenarios: [(&str, Script); 9] = [
        (ASKER, ask),
        (ASKER, whisper),
        (COMMANDER, spam),
        (OPERATOR, administer),
        (ASKER, wonder),
        (OPERATOR, complete),
        (OPERATOR, overtake),
        (OPERATOR, tally),
        (ASKER, tally),
    ];
    compare_scenarios((vanilla, None), (ours, None), "commands", &scenarios)
}

pub fn run(session: &mut Session, commands: &[&str]) {
    for command in commands {
        session.answered(&format!("/{command}"), &[play::chat_command(command)]);
    }
}

pub fn check_granted(session: &mut Session, namespace: &str, names: &[&str]) {
    let checks: Vec<String> = names.iter().map(|name| format!("execute if entity @s[advancements={{{namespace}:{name}=true}}]")).collect();
    let revokes: Vec<String> = names.iter().map(|name| format!("advancement revoke @s only {namespace}:{name}")).collect();
    let lines: Vec<&str> = checks.iter().chain(&revokes).map(String::as_str).collect();
    run(session, &lines);
}

pub fn resave_chunks(session: &mut Session, spots: &[&str]) {
    session.step("lets scheduled ticks run", &[play::client_tick_end()], STEP);
    for spot in spots {
        run(session, &[&format!("setblock {spot} stone"), &format!("setblock {spot} air")]);
    }
}

pub fn step_ticks(session: &mut Session, ticks: u64) {
    for _ in 0..ticks {
        run(session, &["tick step 1"]);
    }
}

pub fn wait_out_chunk_saves(session: &mut Session) {
    session.step("waits out the chunk save interval", &[play::client_tick_end()], CHUNK_SAVE_INTERVAL);
}

pub fn synced_command(session: &mut Session, command: &str, quiet: Duration) -> u64 {
    synced_step(session, &format!("/{command}"), &[play::chat_command(command)], quiet)
}

pub fn step_ticks_on_sync(session: &mut Session, sync: u64, ticks: u64) {
    let command = format!("tick step {ticks}");
    step_ticks_at_sync(session, sync, &format!("/{command}"), &[play::chat_command(&command)]);
}

pub fn command_in_phase(session: &mut Session, summoned: u64, command: &str, quiet: Duration) {
    let sync = stepping::in_forced_send_phase(session, summoned);
    stepping::step_at_sync(session, sync, &format!("/{command}"), &[play::chat_command(command)], quiet);
}

pub fn step_ticks_in_phase(session: &mut Session, summoned: u64, ticks: u64) {
    let sync = stepping::in_forced_send_phase(session, summoned);
    step_ticks_on_sync(session, sync, ticks);
}

pub fn step_ticks_at_once(session: &mut Session, ticks: u64) {
    let command = format!("tick step {ticks}");
    session.step_ticks(&format!("/{command}"), &[play::chat_command(&command)]);
}

pub fn suggest(session: &mut Session, commands: &[&str]) {
    for (id, command) in (1..).zip(commands) {
        session.answered(&format!("suggest {command:?}"), &[play::command_suggestion(id, command)]);
    }
}

fn long_suggestion() -> String {
    format!("/list {}", "a".repeat(LONG_SUGGESTION))
}

fn wonder(session: &mut Session) {
    let long = long_suggestion();
    suggest(
        session,
        &[
            "",
            "/",
            "/he",
            "/HE",
            "he",
            "/help ",
            "/list u",
            "/list uuids",
            "/msg ",
            "/msg as",
            "/msg @",
            "/gamemode ",
            "/me ",
            "/nonexistent ",
            &long,
        ],
    );
}

fn complete(session: &mut Session) {
    suggest(
        session,
        &[
            "/op ",
            "/deop ",
            "/deop o",
            "/pardon ",
            "/pardon-ip ",
            "/whitelist add ",
            "/whitelist remove ",
            "/kick ",
            "/kick Op",
            "/kick @",
            "/kick @x",
            "/kick @a",
            "/kick @a[",
            "/kick @a[l",
            "/kick @a[limit=1",
            "/kick @a[limit=1,",
            "/kick @a[sort=",
            "/kick @a[sort=ne",
            "/kick @a[gamemode=",
            "/kick @a[gamemode=!c",
            "/kick @a[name=",
            "/kick @a[distance=..5]",
            "/kick @a[nbt=",
            "/kick @a[scores={",
            "/kick @s[",
            "/kick @e[type=",
            "/kick @e[type=zom",
            "/kick @e[type=!#",
            "/kick @e[type=minecraft:",
            "/kick @e[type=#minecraft:sk",
            "/kick @e[type=#minecraft:skeletons,type=",
            "/kick @a ",
            "/gamemode ",
            "/gamemode c",
            "/gamerule ",
            "/gamerule keep_inventory ",
            "/gamerule max_command_forks ",
            "/execute ",
            "/execute a",
            "/execute as @s run li",
            "/execute as \"\u{e9}\u{1f600}\" run li",
        ],
    );
    let long = long_suggestion();
    session.step("/gamemode creative", &[play::chat_command("gamemode creative")], STEP);
    session.step("long suggestion in creative", &[play::command_suggestion(100, &long)], STEP);
    session.step("/gamemode survival", &[play::chat_command("gamemode survival")], STEP);
    session.step("long suggestion in survival", &[play::command_suggestion(101, &long)], STEP);
    session.step("oversized suggestion in survival", &[oversized_suggestion(102)], STEP);
    suggest(session, &["/gamemode "]);
}

fn oversized_suggestion(id: i32) -> Vec<u8> {
    let command = format!("/list {}", "a".repeat(play::MAX_SUGGESTION_COMMAND));
    let mut packet = calcite_protocol::PacketWriter::new(calcite_data::packets::play::serverbound::COMMAND_SUGGESTION);
    packet.varint(id);
    packet.utf(&command, command.len()).expect("an ascii command fits its own length");
    packet.finish()
}

fn ask(session: &mut Session) {
    run(
        session,
        &[
            "help",
            "help list",
            "help nonexistent",
            "help help",
            "list",
            "list uuids",
            "nonexistent",
            "list extra",
            "list ",
            " list",
            "",
            "gamemode creative",
            "Help",
        ],
    );
}

fn whisper(session: &mut Session) {
    run(
        session,
        &[
            "list uuids now caf\u{e9} \u{1f600} 0123456789",
            "me waves hello",
            "me waves at @s",
            "msg Asker Hi me",
            "tell Asker Hi again",
            "w Asker whisper",
            "msg @s selectors",
            "msg Nobody hi",
            "msg Asker",
            "say hi",
            "teammsg hello",
            "tm hello",
        ],
    );
}

fn spam(session: &mut Session) {
    session.transcript.hide_system_chat = true;
    let burst: Vec<Vec<u8>> = (0..SPAM_COMMANDS)
        .map(|_| play::chat_command("list"))
        .collect();
    session.step("burst", &burst, KICK_WAIT);
}

fn administer(session: &mut Session) {
    run(
        session,
        &[
            "op Operator",
            "op @s",
            "op Nobody",
            "op nobody",
            "op Premium",
            "op Outage",
            "op Hangup",
            "op Detailed",
            "op Doubled",
            "op caf\u{e9}",
            "op ThisNameIsWayTooLong",
            "op @e",
            "op @a[name=Nobody]",
            "deop Nobody",
            "deop Nobody",
            "deop Premium",
            "deop Outage",
            "deop caf\u{e9}",
            "deop ThisNameIsWayTooLong",
            "ban",
            "ban Nobody",
            "ban Nobody Again @s",
            "ban Premium Cheating with @s",
            "banlist",
            "banlist players",
            "banlist ips",
            "pardon Nobody",
            "pardon Nobody",
            "pardon Premium",
            "ban-ip 1.2.3.4",
            "ban-ip 1.2.3.4",
            "ban-ip ::1 Testing @s",
            "ban-ip Nobody",
            "ban-ip 01.2.3.4",
            "ban-ip 1.2.3.256",
            "banlist ips",
            "pardon-ip 1.2.3.4",
            "pardon-ip 1.2.3.4",
            "pardon-ip nonsense",
            "pardon-ip ::1",
            "whitelist list",
            "whitelist add Nobody",
            "whitelist add Nobody",
            "whitelist remove Nobody",
            "whitelist remove Nobody",
            "whitelist add @s",
            "whitelist remove @s",
            "whitelist off",
            "whitelist off",
            "whitelist on",
            "whitelist on",
            "whitelist reload",
            "deop @s",
            "op @s",
        ],
    );
}

fn overtake(session: &mut Session) {
    run(session, &["clear @s"]);
    let fill = play::chat_command("item replace entity @s weapon.mainhand with minecraft:diamond");
    session.step("command overtakes a queued slot change", &[play::set_carried_item(1), fill], STEP);
    session.step("holds the first slot again", &[play::set_carried_item(0)], STEP);
    run(session, &["clear @s"]);
}

fn tally(session: &mut Session) {
    session.step("requests its statistics", &[play::client_command(play::REQUEST_STATS)], STEP);
    session.step("requests its statistics again", &[play::client_command(play::REQUEST_STATS)], STEP);
    session.step("requests the game rule values", &[play::client_command(play::REQUEST_GAME_RULE_VALUES)], STEP);
}
