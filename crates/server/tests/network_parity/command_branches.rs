use std::net::SocketAddr;

use super::commands::run;
use super::datapacks::run_reloading;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "command-branches";

const SETUP: &[&str] = &["gamerule random_tick_speed 0", r#"item replace entity @s weapon.mainhand with stick[custom_data={x:"hi"}]"#];
const MACROS: &[&str] = &[r#"function a:macro with entity @s SelectedItem.components."minecraft:custom_data""#, "function a:macro with entity @s Pos"];
const DATA: &[&str] = &[
    "data modify storage t:a l set value [1,2]",
    "data modify storage t:a s set value \"abcdef\"",
    "data modify storage t:a l prepend from storage t:a l[1]",
    "data modify storage t:a l prepend string entity @s Dimension 10",
    "data modify storage t:a l insert 1 string storage t:a s 0 2",
    "data modify storage t:a c merge string storage t:a s",
    r#"data modify storage t:a l append compute default integer provider {type:"minecraft:constant",value:3}"#,
    "data get storage t:a",
    "setblock 5 -60 5 chest",
    "data modify block 5 -60 5 Items append from entity @s Inventory[0]",
    "data get block 5 -60 5 Items",
    "data remove block 5 -60 5 Items",
    "setblock 5 -60 5 air",
    "data remove storage t:a l",
    "data remove storage t:a s",
];
const ADVANCEMENTS: &[&str] = &[
    "gamerule show_advancement_messages false",
    "advancement grant @s everything",
    "advancement revoke @s until minecraft:story/enter_the_nether",
    "advancement revoke @s until minecraft:story/enter_the_nether",
    "advancement revoke @s everything",
    "gamerule show_advancement_messages true",
];
const SCOREBOARD: &[&str] = &[
    "scoreboard objectives add o dummy",
    "scoreboard players set @s o 1",
    "scoreboard objectives setdisplay sidebar o",
    "scoreboard players display numberformat @s o blank",
    "scoreboard objectives remove o",
];
const BOSSBARS: &[&str] = &[
    "bossbar add a \"A\"",
    "bossbar set a players @a",
    "bossbar set a style notched_6",
    "bossbar set a style notched_12",
    "bossbar set a style notched_20",
    "bossbar set a style progress",
    "bossbar set a style progress",
    "bossbar set a color blue",
    "bossbar remove a",
];
const TEAMS: &[&str] = &[
    "team add t",
    "team modify t collisionRule always",
    "team modify t collisionRule pushOtherTeams",
    "team modify t deathMessageVisibility hideForOwnTeam",
    "team modify t nametagVisibility never",
    "team remove t",
];
const COMPUTE: &[&str] = &[
    r#"compute default float provider {type:"minecraft:constant",value:1.5} 2.5"#,
    r#"compute entity @s float provider {type:"minecraft:constant",value:0.3}"#,
];
const ITEMS: &[&str] = &[
    "setblock 3 -60 3 chest",
    "item replace block 3 -60 3 container.0 with diamond 5",
    r#"item override entity @s hotbar.* from block 3 -60 3 container.0 {function:"minecraft:set_count",count:2}"#,
    "item fill block 3 -60 3 container.* from entity @s weapon.mainhand",
    "data get block 3 -60 3 Items",
    "data get entity @s Inventory",
    "clear",
    "data remove block 3 -60 3 Items",
    "setblock 3 -60 3 air",
];
const SOUNDS: &[&str] = &[
    "playsound minecraft:block.note_block.harp record @s",
    "playsound minecraft:block.note_block.harp master @s",
    "playsound minecraft:block.note_block.harp block @s",
    "playsound minecraft:block.note_block.harp weather @s",
    "stopsound @s hostile minecraft:entity.zombie.ambient",
    "stopsound @s ambient",
    "stopsound @s neutral",
    "stopsound @s player",
    "stopsound @s ui",
    "stopsound @s voice",
    "stopsound @s music",
];
const RULES: &[&str] = &[
    "gamerule fall_damage false",
    "gamerule fall_damage",
    "gamerule fall_damage true",
    "gamerule fire_damage",
    "gamerule drowning_damage",
    "gamerule freeze_damage",
    "gamerule spawn_monsters",
    "gamerule spawn_phantoms",
    "gamerule spawn_wardens",
    "gamerule show_advancement_messages",
    "gamerule command_block_output",
    "gamerule forgive_dead_players",
    "gamerule global_sound_events",
    "gamerule lava_source_conversion",
    "gamerule spread_vines",
    "gamerule projectiles_can_break_blocks",
    "gamerule ender_pearls_vanish_on_death",
    "gamerule allow_entering_nether_using_portals",
    "gamerule max_snow_accumulation_height",
    "gamerule block_explosion_drop_decay",
    "gamerule mob_explosion_drop_decay",
    "gamerule tnt_explosion_drop_decay",
    "gamerule player_movement_check",
    "gamerule elytra_movement_check",
];
const PACKS: &[&str] = &[
    "datapack disable \"file/a\"",
    "datapack disable \"file/b\"",
    "datapack disable \"file/c\"",
    "datapack enable \"file/a\" first",
    "datapack enable \"file/b\" last",
    "datapack enable \"file/c\" before \"file/a\"",
    "datapack list enabled",
    "datapack disable \"file/c\"",
    "datapack enable \"file/c\" after \"vanilla\"",
    "datapack list enabled",
    "datapack disable \"file/c\"",
    "datapack enable \"file/c\" after \"file/nope\"",
    "datapack disable \"file/b\"",
    "datapack enable \"file/c\" after \"file/b\"",
    "datapack enable \"file/b\"",
    "datapack enable \"file/c\"",
    "datapack list enabled",
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, branches)])
}

fn branches(session: &mut Session) {
    for commands in [SETUP, MACROS, DATA, ADVANCEMENTS, SCOREBOARD, BOSSBARS, TEAMS, COMPUTE, ITEMS, SOUNDS, RULES] {
        run(session, commands);
    }
    run_reloading(session, PACKS);
}
