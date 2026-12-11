use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "block-odds";
const SETTLE: Duration = Duration::from_millis(1500);
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const HAY: [i32; 3] = [2, -60, 0];
const SETUP: &[&str] = &[
    "gamerule advance_time false",
    "gamerule random_tick_speed 0",
    "time set 6000",
    "tp @s 0.5 -60 0.5 -90 30",
    "setblock 2 -60 0 hay_block",
    "item replace entity @s weapon.mainhand with campfire",
];
const SIGNALS: &[&str] = &[
    "execute if block 2 -59 0 campfire[signal_fire=true]",
    "setblock 2 -60 0 stone",
    "execute if block 2 -59 0 campfire[signal_fire=false]",
    "setblock 2 -60 0 hay_block",
    "execute if block 2 -59 0 campfire[signal_fire=true]",
];
const CAULDRONS: &[&str] = &[
    "setblock 0 -60 6 water_cauldron[level=3]",
    "setblock 3 -60 6 powder_snow_cauldron[level=2]",
    r#"summon item 0.5 -59.2 6.5 {Fire:200s,PickupDelay:32767s,Item:{id:"minecraft:stick",count:1}}"#,
    r#"summon item 3.5 -59.2 6.5 {Fire:200s,PickupDelay:32767s,Item:{id:"minecraft:stick",count:1}}"#,
];
const CAULDRON_LOOKS: &[&str] = &[
    "execute if block 0 -60 6 water_cauldron[level=2]",
    "execute if block 3 -60 6 water_cauldron[level=1]",
    "execute as @e[type=item] run data get entity @s Fire",
    "kill @e[type=item]",
];
const JUKEBOX: &[&str] = &[
    "tick freeze",
    "setblock 6 -60 -4 redstone_lamp",
    r#"setblock 6 -60 -3 jukebox[has_record=true]{RecordItem:{id:"minecraft:music_disc_13",count:1},ticks_since_song_started:3570L}"#,
    r#"setblock 9 -59 -3 chest{Items:[{Slot:2b,id:"minecraft:music_disc_cat",count:1}]}"#,
    "setblock 9 -60 -4 redstone_lamp",
    r#"setblock 9 -60 -3 jukebox[has_record=true,playlist_mode=true]{RecordItem:{id:"minecraft:music_disc_13",count:1},ticks_since_song_started:3570L}"#,
    r#"setblock 12 -59 -3 chest{Items:[{Slot:0b,id:"minecraft:music_disc_cat",count:1}]}"#,
    "setblock 12 -60 -3 jukebox[playlist_mode=true]",
    "setblock 15 -59 -3 chest",
    "setblock 15 -60 -4 redstone_lamp",
    r#"setblock 15 -60 -3 jukebox[has_record=true,playlist_mode=true]{RecordItem:{id:"minecraft:music_disc_13",count:1},ticks_since_song_started:3570L}"#,
    r#"setblock 18 -59 -3 chest[type=left,facing=north]{Items:[{Slot:0b,id:"minecraft:music_disc_cat",count:1}]}"#,
    "setblock 19 -59 -3 chest[type=right,facing=north]",
    "setblock 18 -60 -4 redstone_lamp",
    r#"setblock 18 -60 -3 jukebox[has_record=true]{RecordItem:{id:"minecraft:music_disc_13",count:1},ticks_since_song_started:3570L}"#,
    "setblock 21 -60 -3 jukebox",
    r#"setblock 21 -59 -3 chest{Items:[{Slot:4b,id:"minecraft:music_disc_cat",count:1}]}"#,
];
const JUKEBOX_LOOKS: &[&str] = &[
    "data get block 6 -60 -3",
    "execute if block 6 -60 -4 redstone_lamp[lit=false]",
    "data get block 9 -60 -3",
    "data get block 9 -59 -3 Items",
    "execute if block 9 -60 -4 redstone_lamp[lit=true]",
    "data get block 12 -60 -3",
    "data get block 12 -59 -3 Items",
    "execute if block 12 -60 -3 jukebox[has_record=true,playlist_mode=true]",
    "data get block 15 -60 -3 RecordItem",
    "execute if block 15 -60 -4 redstone_lamp[lit=true]",
    "data get block 18 -60 -3",
    "execute if block 18 -60 -3 jukebox[playlist_mode=false]",
    "execute if block 18 -60 -4 redstone_lamp[lit=false]",
    "data get block 21 -60 -3 RecordItem",
    "data get block 21 -59 -3 Items",
    "execute if block 21 -60 -3 jukebox[has_record=true,playlist_mode=true]",
    "fill 6 -60 -3 21 -60 -3 air",
    "tick unfreeze",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, odds)])
}

fn odds(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.mask_note_colors = true;
    run(session, SETUP);
    let hand = Sequence::default();
    session.step("places a campfire on hay", &[hand.click(MAIN_HAND, HAY, Direction::Up, TOP)], SETTLE);
    run(session, SIGNALS);
    run(session, CAULDRONS);
    session.step("lets the burning sticks drop into the cauldrons", &[play::client_tick_end()], SETTLE);
    run(session, CAULDRON_LOOKS);
    run(session, JUKEBOX);
    run(session, &["tick step 30"]);
    session.step("lets the songs run out", &[play::client_tick_end()], SETTLE);
    run(session, JUKEBOX_LOOKS);
}
