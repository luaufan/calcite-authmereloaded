use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use calcite_nbt::Tag;
use calcite_protocol::play;

use super::commands::run;
use super::datapacks::edit_level;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "hardcore";
const SETTLE: Duration = Duration::from_millis(1500);
const PERFORM_RESPAWN: i32 = 0;
const LOOKS: &[&str] = &["difficulty", "difficulty easy", "difficulty", "gamemode survival", "gamerule keep_inventory true"];
const AFTER: &[&str] = &["data get entity @s playerGameType", "gamemode survival", "data get entity @s playerGameType", "gamemode creative"];

pub fn prepare_world(group: &str, world: &Path) {
    if group != GROUP {
        return;
    }
    edit_level(world, |data| {
        let Some(Tag::Compound(settings)) = data.get_mut("difficulty_settings") else {
            panic!("the test world saves its difficulty settings");
        };
        settings.insert("hardcore".to_owned(), Tag::Byte(1));
    });
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, die_for_good)])
}

fn die_for_good(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, LOOKS);
    session.step("/kill @s", &[play::chat_command("kill @s")], SETTLE);
    session.defer_teleports();
    session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    session.confirm_teleport();
    session.transcript.confirm_teleports = true;
    session.step("loads in", &[play::client_tick_end()], SETTLE);
    run(session, AFTER);
}
