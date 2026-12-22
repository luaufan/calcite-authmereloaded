use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_data::entity_data_ids::{CAMEL_LAST_POSE_CHANGE_TICK, WOLF_DATA_ANGER_END_TIME};
use calcite_protocol::play;

use super::commands::{command_in_phase, run, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, OFF_HAND, Sequence};
use super::join::Session;
use super::pair::Pair;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scenarios};
use super::stepping;

const SETUP: &[&str] = &["tp @s 8.5 -60 8.5 0 0", "gamerule natural_health_regeneration false", "tick freeze"];
const NOISE_SETUP: &[&str] = &["tp @s 96.5 145 -31.5 0 0", "gamerule natural_health_regeneration false", "tick freeze"];
const KILL: &[&str] = &["kill @e[tag=wild]"];
const THAW: &[&str] = &["tick unfreeze"];
const SETTLE_SAVES: &[&str] = &["fill -16 -64 -16 31 -64 47 minecraft:stone replace minecraft:bedrock"];
const REST: &[&str] = &[
    "kill @e[type=item]",
    "kill @e[type=experience_orb]",
    "kill @e[type=#minecraft:arrows]",
    "kill @e[type=trident]",
    "tp @s 8.5 -60 8.5",
];
const THAWED: &[&[&str]] = &[SETTLE_SAVES, REST, THAW];
const FROZEN: &[&[&str]] = &[SETTLE_SAVES];
const LUSH_SETTLE_SAVES: &[&str] = &["fill -40 -64 -40 39 -64 39 minecraft:stone replace minecraft:bedrock"];
const NOISE_SETTLE: &[&str] = &["fill 48 -64 -80 159 -64 31 minecraft:stone replace minecraft:bedrock", "save-all flush"];
const FIRST_TICKS: u64 = 120;
const LAST_TICKS: u64 = 80;
const DEATH_TICKS: u64 = 25;
const SETTLE: Duration = Duration::from_millis(500);
const BLOCK_TOP: [f32; 3] = [0.5, 0.5625, 0.5];

pub const BEARS_GROUP: &str = "wild-bears";
pub const FOXES_GROUP: &str = "wild-foxes";
pub const PANDAS_GROUP: &str = "wild-pandas";
pub const CATS_GROUP: &str = "wild-cats";
pub const ENDERMEN_GROUP: &str = "wild-endermen";
pub const SLIMES_GROUP: &str = "wild-slimes";
pub const DROWNED_GROUP: &str = "wild-drowned";
pub const RAIDERS_GROUP: &str = "wild-raiders";
pub const UNDEAD_GROUP: &str = "wild-undead";
pub const FARM_GROUP: &str = "wild-farm";
pub const VILLAGE_GROUP: &str = "wild-village";
pub const NETHER_GROUP: &str = "wild-nether";
pub const HERDS_GROUP: &str = "wild-herds";
pub const POND_GROUP: &str = "wild-pond";
pub const MEADOW_GROUP: &str = "wild-meadow";
pub const SEA_GROUP: &str = "wild-sea";
pub const DARK_GROUP: &str = "wild-dark";
pub const RARE_GROUP: &str = "wild-rare";
pub const BRUTES_GROUP: &str = "wild-brutes";
pub const SKY_GROUP: &str = "wild-sky";
pub const ODD_GROUP: &str = "wild-odd";
pub const WARDEN_GROUP: &str = "wild-warden";
pub const STEEDS_GROUP: &str = "wild-steeds";
pub const SHELLS_GROUP: &str = "wild-shells";
pub const DEEP_GROUP: &str = "wild-deep";
pub const CASTERS_GROUP: &str = "wild-casters";
pub const CHORES_GROUP: &str = "wild-chores";
pub const WITHER_GROUP: &str = "wild-wither";
pub const WOLOLO_GROUP: &str = "wild-wololo";
pub const RAID_GROUP: &str = "wild-raid";
pub const BEDTIME_GROUP: &str = "wild-bedtime";
pub const AMBUSH_GROUP: &str = "wild-ambush";
pub const SUMMONERS_GROUP: &str = "wild-summoners";
pub const FIRE_GROUP: &str = "wild-fire";
pub const GUSTS_GROUP: &str = "wild-gusts";
pub const STARE_GROUP: &str = "wild-stare";
pub const ROAR_GROUP: &str = "wild-roar";
pub const DAYLIGHT_GROUP: &str = "wild-daylight";
pub const SWARM_GROUP: &str = "wild-swarm";
pub const FROST_GROUP: &str = "wild-frost";
pub const STATUES_GROUP: &str = "wild-statues";
pub const CUBS_GROUP: &str = "wild-cubs";
pub const BERRIES_GROUP: &str = "wild-berries";
pub const CHARGE_GROUP: &str = "wild-charge";
pub const GOO_GROUP: &str = "wild-goo";
pub const BOARS_GROUP: &str = "wild-boars";
pub const HEALERS_GROUP: &str = "wild-healers";
pub const BLINK_GROUP: &str = "wild-blink";
pub const EGGS_GROUP: &str = "wild-eggs";
pub const BELL_GROUP: &str = "wild-bell";
pub const VICTORY_GROUP: &str = "wild-victory";
pub const TRIDENT_GROUP: &str = "wild-trident";
pub const HOLD_GROUP: &str = "wild-hold";
pub const FADING_GROUP: &str = "wild-fading";
pub const TRUST_GROUP: &str = "wild-trust";
pub const SNEEZE_GROUP: &str = "wild-sneeze";
pub const GRUMPY_GROUP: &str = "wild-grumpy";
pub const LURE_GROUP: &str = "wild-lure";
pub const MIMIC_GROUP: &str = "wild-mimic";
pub const BULLETS_GROUP: &str = "wild-bullets";
pub const SHOULDER_GROUP: &str = "wild-shoulder";
pub const SPLIT_GROUP: &str = "wild-split";
pub const CARAVAN_GROUP: &str = "wild-caravan";
pub const CREEP_GROUP: &str = "wild-creep";
pub const SHY_GROUP: &str = "wild-shy";
pub const DREAD_GROUP: &str = "wild-dread";
pub const TOW_GROUP: &str = "wild-tow";
pub const VOLLEY_GROUP: &str = "wild-volley";
pub const BARTER_GROUP: &str = "wild-barter";
pub const BEG_GROUP: &str = "wild-beg";
pub const TONGUE_GROUP: &str = "wild-tongue";
pub const SWOOP_GROUP: &str = "wild-swoop";
pub const NAP_GROUP: &str = "wild-nap";
pub const HEXES_GROUP: &str = "wild-hexes";
pub const GIFT_GROUP: &str = "wild-gift";
pub const HIVE_GROUP: &str = "wild-hive";
pub const RAM_GROUP: &str = "wild-ram";
pub const KILLER_GROUP: &str = "wild-killer";
pub const FLUTTER_GROUP: &str = "wild-flutter";
pub const DIVE_GROUP: &str = "wild-dive";
pub const SNATCH_GROUP: &str = "wild-snatch";
pub const FROGSPAWN_GROUP: &str = "wild-frogspawn";
pub const MELEE_GROUP: &str = "wild-melee";
pub const DIG_GROUP: &str = "wild-dig";
pub const HEED_GROUP: &str = "wild-heed";
pub const SURFACE_GROUP: &str = "wild-surface";
pub const WORRIED_GROUP: &str = "wild-worried";
pub const STUCK_GROUP: &str = "wild-stuck";
pub const PIKE_GROUP: &str = "wild-pike";
pub const CRAMPED_GROUP: &str = "wild-cramped";
pub const HOP_GROUP: &str = "wild-hop";
pub const WINGS_GROUP: &str = "wild-wings";
pub const STRAFE_GROUP: &str = "wild-strafe";
pub const SIEGE_GROUP: &str = "wild-siege";
pub const TRADER_GROUP: &str = "wild-trader";
pub const PROTECTOR_GROUP: &str = "wild-protector";
pub const SUMMON_GROUP: &str = "wild-summon";
pub const STOMP_GROUP: &str = "wild-stomp";
pub const CRACK_GROUP: &str = "wild-crack";
pub const RIDE_GROUP: &str = "wild-ride";
pub const POPPY_GROUP: &str = "wild-poppy";
pub const GHASTLING_GROUP: &str = "wild-ghastling";
pub const TRAP_GROUP: &str = "wild-trap";
pub const BRED_GROUP: &str = "wild-bred";
pub const GOSSIP_GROUP: &str = "wild-gossip";
pub const MORNING_GROUP: &str = "wild-morning";
pub const PIERCE_GROUP: &str = "wild-pierce";
pub const STAND_GROUP: &str = "wild-stand";
pub const EGG_GROUP: &str = "wild-egg";
pub const EMBERS_GROUP: &str = "wild-embers";
pub const CHANCE_GROUP: &str = "wild-chance";
pub const SPAWNING_GROUP: &str = "wild-spawning";
pub const LUSH_SPAWNING_GROUP: &str = "wild-lush-spawning";
pub const NETHER_SPAWNING_GROUP: &str = "wild-nether-spawning";
pub const END_SPAWNING_GROUP: &str = "wild-end-spawning";
pub const NOISE_SPAWNING_GROUP: &str = "wild-noise-spawning";
pub const NOISE_TICKS_GROUP: &str = "wild-noise-ticks";
pub const FAR_SPAWNING_DISTANCE: u8 = 3;
pub const FAR_SPAWNING_PROPERTIES: &str = "simulation-distance=3
";
const PASSED: &str = "Test passed";

pub struct Wild {
    pub group: &'static str,
    scene: &'static [&'static str],
    masked: Option<u8>,
    mobs: &'static [&'static str],
    looks: &'static [&'static str],
    script: Script,
}

pub const ALL: [&Wild; 117] = [&BEARS, &FOXES, &PANDAS, &CATS, &ENDERMEN, &SLIMES, &DROWNED, &RAIDERS, &UNDEAD, &FARM, &VILLAGE, &NETHER, &HERDS, &POND, &MEADOW, &SEA, &DARK, &RARE, &BRUTES, &SKY, &ODD, &WARDEN, &STEEDS, &SHELLS, &DEEP, &CASTERS, &CHORES, &WITHER, &WOLOLO, &RAID, &BEDTIME, &AMBUSH, &SUMMONERS, &FIRE, &GUSTS, &STARE, &ROAR, &DAYLIGHT, &SWARM, &FROST, &STATUES, &CUBS, &BERRIES, &CHARGE, &GOO, &BOARS, &HEALERS, &BLINK, &EGGS, &BELL, &VICTORY, &TRIDENT, &HOLD, &FADING, &TRUST, &SNEEZE, &GRUMPY, &LURE, &MIMIC, &BULLETS, &SHOULDER, &SPLIT, &CARAVAN, &CREEP, &SHY, &DREAD, &TOW, &VOLLEY, &BARTER, &BEG, &TONGUE, &SWOOP, &NAP, &HEXES, &GIFT, &HIVE, &RAM, &KILLER, &FLUTTER, &DIVE, &SNATCH, &FROGSPAWN, &MELEE, &DIG, &HEED, &SURFACE, &WORRIED, &STUCK, &PIKE, &CRAMPED, &HOP, &WINGS, &STRAFE, &SIEGE, &TRADER, &PROTECTOR, &SUMMON, &STOMP, &CRACK, &RIDE, &POPPY, &GHASTLING, &TRAP, &BRED, &GOSSIP, &MORNING, &PIERCE, &STAND, &EGG, &EMBERS, &CHANCE, &SPAWNING, &LUSH_SPAWNING, &NETHER_SPAWNING, &END_SPAWNING, &NOISE_SPAWNING, &NOISE_TICKS];

pub const BEARS: Wild = Wild {
    group: BEARS_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon polar_bear 8.5 -60 16.5 {UUID:[I;9,9,8,1],Rotation:[0f,0f],Tags:["wild"]}"#,
        r#"summon polar_bear 4.5 -60 18.5 {UUID:[I;9,9,8,2],Rotation:[90f,0f],Age:-24000,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-000800000001 Pos",
        "data get entity 00000009-0000-0009-0000-000800000002 Pos",
        "data get entity 00000009-0000-0009-0000-000800000001 Rotation",
        "data get entity 00000009-0000-0009-0000-000800000002 Rotation",
    ],
    script: |session| play(session, &BEARS),
};

pub const FOXES: Wild = Wild {
    group: FOXES_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon fox 14.5 -60 8.5 {UUID:[I;9,9,9,1],Rotation:[90f,0f],Tags:["wild"]}"#,
        r#"summon fox 14.5 -60 13.5 {UUID:[I;9,9,9,2],Type:"snow",Rotation:[180f,0f],Tags:["wild"]}"#,
        r#"summon chicken 19.5 -60 10.5 {UUID:[I;9,9,9,3],Tags:["wild"]}"#,
        r#"summon chicken 20.5 -60 14.5 {UUID:[I;9,9,9,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000900000001 Pos", "data get entity 00000009-0000-0009-0000-000900000002 Pos"],
    script: |session| play(session, &FOXES),
};

pub const PANDAS: Wild = Wild {
    group: PANDAS_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon panda 12.5 -60 12.5 {UUID:[I;9,9,10,1],MainGene:"playful",HiddenGene:"playful",Tags:["wild"]}"#,
        r#"summon panda 4.5 -60 14.5 {UUID:[I;9,9,10,2],MainGene:"lazy",HiddenGene:"lazy",Tags:["wild"]}"#,
        r#"summon panda 8.5 -60 16.5 {UUID:[I;9,9,10,3],MainGene:"normal",HiddenGene:"weak",Age:-24000,Tags:["wild"]}"#,
        r#"summon item 10.5 -60 14.5 {UUID:[I;9,9,10,4],Item:{id:"minecraft:bamboo",count:3},Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000a00000001 Pos", "data get entity 00000009-0000-0009-0000-000a00000003 Pos"],
    script: |session| play(session, &PANDAS),
};

pub const CATS: Wild = Wild {
    group: CATS_GROUP,
    scene: &["setblock 12 -60 14 oak_leaves[persistent=true]"],
    masked: None,
    mobs: &[
        r#"summon cat 12.5 -60 10.5 {UUID:[I;9,9,11,1],variant:"minecraft:black",Tags:["wild"]}"#,
        r#"summon cat 5.5 -60 13.5 {UUID:[I;9,9,11,2],variant:"minecraft:tabby",Age:-24000,Tags:["wild"]}"#,
        r#"summon parrot 12.5 -59 14.5 {UUID:[I;9,9,11,3],Variant:2,Tags:["wild"]}"#,
        r#"summon ocelot 3.5 -60 18.5 {UUID:[I;9,9,11,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000b00000001 Pos", "data get entity 00000009-0000-0009-0000-000b00000003 Pos"],
    script: |session| play(session, &CATS),
};

pub const ENDERMEN: Wild = Wild {
    group: ENDERMEN_GROUP,
    scene: &["tp @s 8.5 -60 8.5 0 -8"],
    masked: None,
    mobs: &[
        r#"summon enderman 8.5 -60 18.5 {UUID:[I;9,9,12,1],Rotation:[180f,0f],Tags:["wild"]}"#,
        r#"summon enderman 16.5 -60 4.5 {UUID:[I;9,9,12,2],Rotation:[90f,0f],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000c00000001 Pos", "data get entity 00000009-0000-0009-0000-000c00000002 carriedBlockState"],
    script: |session| play(session, &ENDERMEN),
};

pub const SLIMES: Wild = Wild {
    group: SLIMES_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon slime 8.5 -60 14.5 {UUID:[I;9,9,13,1],Size:1,Tags:["wild"]}"#,
        r#"summon slime 13.5 -60 9.5 {UUID:[I;9,9,13,2],Size:0,Tags:["wild"]}"#,
        r#"summon magma_cube 3.5 -60 12.5 {UUID:[I;9,9,13,3],Size:1,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000d00000001 Pos", "data get entity 00000009-0000-0009-0000-000d00000003 Pos"],
    script: |session| play_ending(session, &SLIMES, SETUP, &[KILL, KILL_SPLITS], THAWED),
};

pub const DROWNED: Wild = Wild {
    group: DROWNED_GROUP,
    scene: &["time set 18000", "fill 4 -62 13 14 -61 23 water"],
    masked: None,
    mobs: &[
        r#"summon drowned 9.5 -62 18.5 {UUID:[I;9,9,14,1],equipment:{mainhand:{id:"minecraft:trident",count:1}},Tags:["wild"]}"#,
        r#"summon drowned 6.5 -62 15.5 {UUID:[I;9,9,14,2],Tags:["wild"]}"#,
        r#"summon drowned 12.5 -62 21.5 {UUID:[I;9,9,14,3],IsBaby:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000e00000001 Pos", "data get entity 00000009-0000-0009-0000-000e00000002 Pos"],
    script: |session| play(session, &DROWNED),
};

pub const RAIDERS: Wild = Wild {
    group: RAIDERS_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon villager 12.5 -60 12.5 {UUID:[I;9,9,15,1],Tags:["wild"]}"#,
        r#"summon vindicator 16.5 -60 18.5 {UUID:[I;9,9,15,2],equipment:{mainhand:{id:"minecraft:iron_axe",count:1}},Tags:["wild"]}"#,
        r#"summon pillager 2.5 -60 20.5 {UUID:[I;9,9,15,3],equipment:{mainhand:{id:"minecraft:crossbow",count:1}},Tags:["wild"]}"#,
        r#"summon witch 18.5 -60 4.5 {UUID:[I;9,9,15,4],Tags:["wild"]}"#,
        r#"summon evoker 0.5 -60 4.5 {UUID:[I;9,9,15,5],Tags:["wild"]}"#,
        r#"summon ravager 8.5 -60 26.5 {UUID:[I;9,9,15,6],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-000f00000001 Pos", "data get entity 00000009-0000-0009-0000-000f00000006 Pos"],
    script: |session| play(session, &RAIDERS),
};

pub const UNDEAD: Wild = Wild {
    group: UNDEAD_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon zombie 8.5 -60 20.5 {UUID:[I;9,9,16,1],Rotation:[180f,0f],Tags:["wild"]}"#,
        r#"summon skeleton 18.5 -60 14.5 {UUID:[I;9,9,16,2],equipment:{mainhand:{id:"minecraft:bow",count:1}},Rotation:[90f,0f],Tags:["wild"]}"#,
        r#"summon creeper 0.5 -60 16.5 {UUID:[I;9,9,16,3],Tags:["wild"]}"#,
        r#"summon spider 16.5 -60 0.5 {UUID:[I;9,9,16,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001000000001 Pos", "data get entity 00000009-0000-0009-0000-001000000004 Pos"],
    script: |session| play(session, &UNDEAD),
};

pub const FARM: Wild = Wild {
    group: FARM_GROUP,
    scene: &[],
    masked: Some(WOLF_DATA_ANGER_END_TIME),
    mobs: &[
        r#"summon cow 8.5 -60 16.5 {UUID:[I;9,9,17,1],Tags:["wild"]}"#,
        r#"summon sheep 12.5 -60 18.5 {UUID:[I;9,9,17,2],Tags:["wild"]}"#,
        r#"summon pig 4.5 -60 14.5 {UUID:[I;9,9,17,3],Tags:["wild"]}"#,
        r#"summon chicken 14.5 -60 10.5 {UUID:[I;9,9,17,4],Tags:["wild"]}"#,
        r#"summon wolf 2.5 -60 4.5 {UUID:[I;9,9,17,5],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001100000002 Pos", "data get entity 00000009-0000-0009-0000-001100000005 Pos"],
    script: |session| play(session, &FARM),
};

pub const VILLAGE: Wild = Wild {
    group: VILLAGE_GROUP,
    scene: &["time set 1000", "setblock 14 -60 14 minecraft:composter", "setblock 4 -60 16 minecraft:red_bed[facing=north,part=foot]", "setblock 4 -60 15 minecraft:red_bed[facing=north,part=head]"],
    masked: None,
    mobs: &[
        r#"summon villager 10.5 -60 14.5 {UUID:[I;9,9,18,1],Tags:["wild"]}"#,
        r#"summon villager 6.5 -60 12.5 {UUID:[I;9,9,18,2],Age:-24000,Tags:["wild"]}"#,
        r#"summon iron_golem 12.5 -60 4.5 {UUID:[I;9,9,18,3],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001200000001 Brain", "data get entity 00000009-0000-0009-0000-001200000003 Pos"],
    script: |session| play(session, &VILLAGE),
};

pub const NETHER: Wild = Wild {
    group: NETHER_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon piglin 10.5 -60 16.5 {UUID:[I;9,9,19,1],equipment:{mainhand:{id:"minecraft:crossbow",count:1}},Tags:["wild"]}"#,
        r#"summon hoglin 16.5 -60 8.5 {UUID:[I;9,9,19,2],Tags:["wild"]}"#,
        r#"summon zombified_piglin 2.5 -60 12.5 {UUID:[I;9,9,19,3],equipment:{mainhand:{id:"minecraft:golden_sword",count:1}},Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001300000001 Pos", "data get entity 00000009-0000-0009-0000-001300000002 Pos"],
    script: |session| play(session, &NETHER),
};

pub const HERDS: Wild = Wild {
    group: HERDS_GROUP,
    scene: &[],
    masked: Some(CAMEL_LAST_POSE_CHANGE_TICK),
    mobs: &[
        r#"summon goat 12.5 -60 14.5 {UUID:[I;9,9,20,1],Tags:["wild"]}"#,
        r#"summon frog 4.5 -60 12.5 {UUID:[I;9,9,20,2],Tags:["wild"]}"#,
        r#"summon armadillo 14.5 -60 4.5 {UUID:[I;9,9,20,3],Tags:["wild"]}"#,
        r#"summon camel 2.5 -60 18.5 {UUID:[I;9,9,20,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001400000001 Pos", "data get entity 00000009-0000-0009-0000-001400000004 Pos"],
    script: |session| play(session, &HERDS),
};

pub const POND: Wild = Wild {
    group: POND_GROUP,
    scene: &["fill 4 -62 13 14 -61 23 water"],
    masked: None,
    mobs: &[
        r#"summon axolotl 9.5 -62 18.5 {UUID:[I;9,9,21,1],Tags:["wild"]}"#,
        r#"summon tadpole 6.5 -62 15.5 {UUID:[I;9,9,21,2],Tags:["wild"]}"#,
        r#"summon cod 12.5 -62 21.5 {UUID:[I;9,9,21,3],Tags:["wild"]}"#,
        r#"summon squid 10.5 -62 14.5 {UUID:[I;9,9,21,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001500000001 Pos", "data get entity 00000009-0000-0009-0000-001500000004 Pos"],
    script: |session| play(session, &POND),
};

pub const MEADOW: Wild = Wild {
    group: MEADOW_GROUP,
    scene: &["fill 10 -60 10 14 -60 14 minecraft:poppy", "setblock 4 -60 4 minecraft:bee_nest[facing=south]"],
    masked: None,
    mobs: &[
        r#"summon bee 6.5 -59 6.5 {UUID:[I;9,9,22,1],Tags:["wild"]}"#,
        r#"summon rabbit 14.5 -60 18.5 {UUID:[I;9,9,22,2],Tags:["wild"]}"#,
        r#"summon horse 2.5 -60 14.5 {UUID:[I;9,9,22,3],Tags:["wild"]}"#,
        r#"summon llama 16.5 -60 6.5 {UUID:[I;9,9,22,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001600000001 Pos", "data get entity 00000009-0000-0009-0000-001600000003 Pos"],
    script: |session| play(session, &MEADOW),
};

pub const SEA: Wild = Wild {
    group: SEA_GROUP,
    scene: &["fill 2 -63 12 16 -61 26 water"],
    masked: None,
    mobs: &[
        r#"summon dolphin 9.5 -62 19.5 {UUID:[I;9,9,23,1],Tags:["wild"]}"#,
        r#"summon turtle 3.5 -63 13.5 {UUID:[I;9,9,23,2],Tags:["wild"]}"#,
        r#"summon salmon 14.5 -63 24.5 {UUID:[I;9,9,23,3],Tags:["wild"]}"#,
        r#"summon pufferfish 12.5 -62 15.5 {UUID:[I;9,9,23,4],Tags:["wild"]}"#,
        r#"summon tropical_fish 5.5 -62 22.5 {UUID:[I;9,9,23,5],Tags:["wild"]}"#,
        r#"summon glow_squid 10.5 -63 24.5 {UUID:[I;9,9,23,6],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001700000001 Pos", "data get entity 00000009-0000-0009-0000-001700000002 Pos"],
    script: |session| play(session, &SEA),
};

pub const DARK: Wild = Wild {
    group: DARK_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon blaze 16.5 -58 16.5 {UUID:[I;9,9,24,1],Tags:["wild"]}"#,
        r#"summon wither_skeleton 0.5 -60 16.5 {UUID:[I;9,9,24,2],equipment:{mainhand:{id:"minecraft:stone_sword",count:1}},Tags:["wild"]}"#,
        r#"summon witch 18.5 -60 4.5 {UUID:[I;9,9,24,3],Tags:["wild"]}"#,
        r#"summon stray 2.5 -60 0.5 {UUID:[I;9,9,24,4],equipment:{mainhand:{id:"minecraft:bow",count:1}},Tags:["wild"]}"#,
        r#"summon husk 14.5 -60 20.5 {UUID:[I;9,9,24,5],Tags:["wild"]}"#,
        r#"summon silverfish 4.5 -60 12.5 {UUID:[I;9,9,24,6],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001800000001 Pos", "data get entity 00000009-0000-0009-0000-001800000003 Pos"],
    script: |session| play(session, &DARK),
};

pub const RARE: Wild = Wild {
    group: RARE_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon allay 6.5 -59 10.5 {UUID:[I;9,9,25,1],equipment:{mainhand:{id:"minecraft:diamond",count:1}},Tags:["wild"]}"#,
        r#"summon item 12.5 -60 12.5 {UUID:[I;9,9,25,6],Item:{id:"minecraft:diamond",count:1},Tags:["wild"]}"#,
        r#"summon sniffer 14.5 -60 4.5 {UUID:[I;9,9,25,2],Tags:["wild"]}"#,
        r#"summon mooshroom 2.5 -60 6.5 {UUID:[I;9,9,25,3],Tags:["wild"]}"#,
        r#"summon donkey 16.5 -60 16.5 {UUID:[I;9,9,25,4],Tags:["wild"]}"#,
        r#"summon snow_golem 4.5 -60 18.5 {UUID:[I;9,9,25,5],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001900000001 Pos", "data get entity 00000009-0000-0009-0000-001900000002 Pos"],
    script: |session| play(session, &RARE),
};

pub const BRUTES: Wild = Wild {
    group: BRUTES_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon piglin_brute 14.5 -60 14.5 {UUID:[I;9,9,26,1],equipment:{mainhand:{id:"minecraft:golden_axe",count:1}},Tags:["wild"]}"#,
        r#"summon zoglin 2.5 -60 16.5 {UUID:[I;9,9,26,2],Tags:["wild"]}"#,
        r#"summon strider 16.5 -60 2.5 {UUID:[I;9,9,26,3],Tags:["wild"]}"#,
        r#"summon cave_spider 4.5 -60 2.5 {UUID:[I;9,9,26,4],Tags:["wild"]}"#,
        r#"summon bogged 18.5 -60 18.5 {UUID:[I;9,9,26,5],equipment:{mainhand:{id:"minecraft:bow",count:1}},Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001a00000001 Pos", "data get entity 00000009-0000-0009-0000-001a00000002 Pos"],
    script: |session| play(session, &BRUTES),
};

pub const SKY: Wild = Wild {
    group: SKY_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon happy_ghast 14.5 -56 14.5 {UUID:[I;9,9,27,1],Tags:["wild"]}"#,
        r#"summon parrot 4.5 -59 14.5 {UUID:[I;9,9,27,2],Variant:2,Tags:["wild"]}"#,
        r#"summon bat 8.5 -57 16.5 {UUID:[I;9,9,27,3],Tags:["wild"]}"#,
        r#"summon breeze 16.5 -60 4.5 {UUID:[I;9,9,27,4],Tags:["wild"]}"#,
        r#"summon phantom 8.5 -50 8.5 {UUID:[I;9,9,27,5],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001b00000001 Pos", "data get entity 00000009-0000-0009-0000-001b00000004 Pos"],
    script: |session| play(session, &SKY),
};

pub const ODD: Wild = Wild {
    group: ODD_GROUP,
    scene: &[
        r#"setblock 4 -60 14 minecraft:copper_chest[facing=east]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:10},{Slot:3b,id:"minecraft:apple",count:2}]}"#,
        "setblock 10 -60 18 minecraft:chest[facing=west]",
    ],
    masked: None,
    mobs: &[
        r#"summon copper_golem 6.5 -60 15.5 {UUID:[I;9,9,28,1],attributes:[{id:"minecraft:movement_speed",base:0.20000000298023224d}],next_weather_age:1000000L,Tags:["wild"]}"#,
        r#"summon sulfur_cube 14.5 -60 4.5 {UUID:[I;9,9,28,2],Size:0,Tags:["wild"]}"#,
        r#"summon creaking 2.5 -60 4.5 {UUID:[I;9,9,28,3],Tags:["wild"]}"#,
        r#"summon vex 12.5 -58 12.5 {UUID:[I;9,9,28,4],Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-001c00000001 Pos",
        "data get entity 00000009-0000-0009-0000-001c00000003 Pos",
        "data get block 10 -60 18 Items",
        "data get block 4 -60 14 Items",
    ],
    script: |session| play(session, &ODD),
};

pub const WARDEN: Wild = Wild {
    group: WARDEN_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon warden 16.5 -60 16.5 {UUID:[I;9,9,29,1],Brain:{memories:{"minecraft:dig_cooldown":{value:{},ttl:1200L}}},anger:{suspects:[{uuid:[I;9,9,29,2],anger:100}]},Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 14.5 {UUID:[I;9,9,29,2],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-001d00000001 Pos", "data get entity 00000009-0000-0009-0000-001d00000002 Pos"],
    script: |session| play(session, &WARDEN),
};

pub const STEEDS: Wild = Wild {
    group: STEEDS_GROUP,
    scene: &[],
    masked: Some(CAMEL_LAST_POSE_CHANGE_TICK),
    mobs: &[
        r#"summon zombie_horse 4.5 -60 16.5 {UUID:[I;9,9,34,1],Tags:["wild"]}"#,
        r#"summon skeleton_horse 12.5 -60 16.5 {UUID:[I;9,9,34,2],Tags:["wild"]}"#,
        r#"summon mule 16.5 -60 12.5 {UUID:[I;9,9,34,3],ChestedHorse:1b,Tags:["wild"]}"#,
        r#"summon wandering_trader 2.5 -60 4.5 {UUID:[I;9,9,34,4],DespawnDelay:48000,Tags:["wild"]}"#,
        r#"summon trader_llama 4.5 -60 2.5 {UUID:[I;9,9,34,5],Tags:["wild"]}"#,
        r#"summon zombie_villager 14.5 -60 4.5 {UUID:[I;9,9,34,6],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon camel_husk 18.5 -60 18.5 {UUID:[I;9,9,34,7],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002200000001 Pos", "data get entity 00000009-0000-0009-0000-002200000004 Pos"],
    script: |session| play(session, &STEEDS),
};

pub const SHELLS: Wild = Wild {
    group: SHELLS_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon shulker 12.5 -60 14.5 {UUID:[I;9,9,35,1],Tags:["wild"]}"#,
        r#"summon shulker 4.5 -60 12.5 {UUID:[I;9,9,35,2],Color:3b,Tags:["wild"]}"#,
        r#"summon ghast 8.5 -48 20.5 {UUID:[I;9,9,35,3],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon endermite 16.5 -60 8.5 {UUID:[I;9,9,35,4],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002300000001 Peek", "data get entity 00000009-0000-0009-0000-002300000003 Pos"],
    script: |session| play(session, &SHELLS),
};

pub const DEEP: Wild = Wild {
    group: DEEP_GROUP,
    scene: &["fill 2 -63 12 16 -61 26 water"],
    masked: None,
    mobs: &[
        r#"summon guardian 9.5 -62 19.5 {UUID:[I;9,9,36,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon elder_guardian 4.5 -62 23.5 {UUID:[I;9,9,36,2],Tags:["wild"]}"#,
        r#"summon squid 13.5 -62 15.5 {UUID:[I;9,9,36,3],Tags:["wild"]}"#,
        r#"summon nautilus 5.5 -62 15.5 {UUID:[I;9,9,36,4],Tags:["wild"]}"#,
        r#"summon zombie_nautilus 13.5 -62 23.5 {UUID:[I;9,9,36,5],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002400000001 Pos", "data get entity 00000009-0000-0009-0000-002400000003 Pos"],
    script: |session| play(session, &DEEP),
};

pub const CASTERS: Wild = Wild {
    group: CASTERS_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon illusioner 14.5 -60 14.5 {UUID:[I;9,9,37,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon parched 4.5 -60 16.5 {UUID:[I;9,9,37,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon villager 16.5 -60 4.5 {UUID:[I;9,9,37,3],Tags:["wild"]}"#,
        r#"summon zombie_horse 2.5 -60 6.5 {UUID:[I;9,9,37,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002500000001 Pos", "data get entity 00000009-0000-0009-0000-002500000002 Pos"],
    script: |session| play(session, &CASTERS),
};

pub const CHORES: Wild = Wild {
    group: CHORES_GROUP,
    scene: &["time set 18000"],
    masked: None,
    mobs: &[
        r#"summon snow_golem 4.5 -60 14.5 {UUID:[I;9,9,38,1],Tags:["wild"]}"#,
        r#"summon zombie 14.5 -60 16.5 {UUID:[I;9,9,38,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon wandering_trader 9.5 -60 18.5 {UUID:[I;9,9,38,3],DespawnDelay:48000,Tags:["wild"]}"#,
        r#"summon iron_golem 2.5 -60 4.5 {UUID:[I;9,9,38,4],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002600000002 Pos", "data get entity 00000009-0000-0009-0000-002600000003 Pos"],
    script: |session| play(session, &CHORES),
};

pub const WITHER: Wild = Wild {
    group: WITHER_GROUP,
    scene: &["fill 2 -60 20 14 -57 22 stone"],
    masked: None,
    mobs: &[
        r#"summon wither 8.5 -56 26.5 {UUID:[I;9,9,39,1],Tags:["wild"]}"#,
        r#"summon cow 14.5 -60 26.5 {UUID:[I;9,9,39,2],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002700000001 Pos", "data get entity 00000009-0000-0009-0000-002700000001 Health"],
    script: |session| play(session, &WITHER),
};

pub const WOLOLO: Wild = Wild {
    group: WOLOLO_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon evoker 30.5 -60 30.5 {UUID:[I;9,9,40,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon sheep 26.5 -60 30.5 {UUID:[I;9,9,40,2],Color:11b,Tags:["wild"]}"#,
        r#"summon sheep 30.5 -60 26.5 {UUID:[I;9,9,40,3],Color:11b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002800000002 Color", "data get entity 00000009-0000-0009-0000-002800000003 Color"],
    script: |session| play(session, &WOLOLO),
};

pub const BEDTIME: Wild = Wild {
    group: BEDTIME_GROUP,
    scene: &[
        "time set 12500",
        "setblock 12 -60 12 minecraft:red_bed[part=foot,facing=east]",
        "setblock 13 -60 12 minecraft:red_bed[part=head,facing=east]",
        "setblock 4 -60 14 minecraft:white_bed[part=foot,facing=north]",
        "setblock 4 -60 13 minecraft:white_bed[part=head,facing=north]",
    ],
    masked: None,
    mobs: &[
        r#"summon villager 14.5 -60 14.5 {UUID:[I;9,9,42,1],Tags:["wild"]}"#,
        r#"summon villager 6.5 -60 16.5 {UUID:[I;9,9,42,2],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002a00000001 Pos", "data get entity 00000009-0000-0009-0000-002a00000002 Pos"],
    script: |session| play(session, &BEDTIME),
};

pub const AMBUSH: Wild = Wild {
    group: AMBUSH_GROUP,
    scene: &["difficulty normal"],
    masked: None,
    mobs: &[
        r#"summon pillager 8.5 -60 22.5 {UUID:[I;9,9,43,1],PersistenceRequired:1b,equipment:{mainhand:{id:"minecraft:crossbow",count:1}},Tags:["wild"]}"#,
        r#"summon illusioner 22.5 -60 8.5 {UUID:[I;9,9,43,2],PersistenceRequired:1b,equipment:{mainhand:{id:"minecraft:bow",count:1}},Tags:["wild"]}"#,
        r#"summon vex 8.5 -56 -4.5 {UUID:[I;9,9,43,3],Tags:["wild"]}"#,
        r#"summon vindicator 24.5 -60 24.5 {UUID:[I;9,9,43,4],PersistenceRequired:1b,Johnny:1b,equipment:{mainhand:{id:"minecraft:iron_axe",count:1}},Tags:["wild"]}"#,
        r#"summon cow 26.5 -60 20.5 {UUID:[I;9,9,43,5],Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-002b00000005 Health"],
    script: |session| play(session, &AMBUSH),
};

pub const SUMMONERS: Wild = Wild {
    group: SUMMONERS_GROUP,
    scene: &["difficulty hard", "gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon villager 12.5 -60 12.5 {UUID:[I;9,9,44,4],Tags:["wild"]}"#,
        r#"summon evoker 8.5 -60 22.5 {UUID:[I;9,9,44,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon ravager 22.5 -60 4.5 {UUID:[I;9,9,44,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon pig 20.5 -60 0.5 {UUID:[I;9,9,44,3],Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-002c00000004 Health", "execute if entity @e[type=vex]"],
    script: |session| play(session, &SUMMONERS),
};

pub const FIRE: Wild = Wild {
    group: FIRE_GROUP,
    scene: &["difficulty normal", "time set 18000", "setblock 8 -60 8 minecraft:smooth_stone_slab", "tp @s 8.5 -59.5 8.5 0 0"],
    masked: None,
    mobs: &[
        r#"summon ghast 26.5 -58 8.5 {UUID:[I;9,9,45,1],Tags:["wild"]}"#,
        r#"summon witch 2.5 -60 20.5 {UUID:[I;9,9,45,2],PersistenceRequired:1b,Fire:120s,Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", r#"execute if entity @e[type=witch,nbt={active_effects:[{id:"minecraft:fire_resistance"}]}]"#],
    script: |session| play_ending(session, &FIRE, SETUP, &[KILL], FROZEN),
};

pub const GUSTS: Wild = Wild {
    group: GUSTS_GROUP,
    scene: &["difficulty normal"],
    masked: None,
    mobs: &[r#"summon breeze 8.5 -60 20.5 {UUID:[I;9,9,46,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-002e00000001 Pos"],
    script: |session| play(session, &GUSTS),
};

pub const STARE: Wild = Wild {
    group: STARE_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true", "tp @s 8.5 -60 8.5 0 -8.8"],
    masked: None,
    mobs: &[r#"summon enderman 8.5 -60 14.5 {UUID:[I;9,9,47,1],PersistenceRequired:1b,Rotation:[180f,0f],Tags:["wild"]}"#],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-002f00000001 Pos"],
    script: play_stare,
};

const LOOK_AWAY: &[&str] = &["tp @s 8.5 -60 8.5 180 0"];
const RUN_OFF: &[&str] = &[
    "fill 7 -61 19 9 -57 21 glass hollow",
    "tp 00000009-0000-0009-0000-002f00000001 8.5 -60 20.5",
    "tp @s 8.5 -60 -14.5 180 0",
];
const LOOK_BACK: &[&str] = &["tp @s ~ ~ ~ facing entity 00000009-0000-0009-0000-002f00000001 eyes"];
const CHASE_TICKS: u64 = 50;
const UNGUARDED: &[&str] = &["effect clear @s resistance"];

fn play_stare(session: &mut Session) {
    use Act::{Run, Step};
    let looks = Run(STARE.looks);
    play_acts(session, &STARE, &[
        Step(FIRST_TICKS),
        looks,
        Run(LOOK_AWAY),
        Step(CHASE_TICKS),
        looks,
        Run(RUN_OFF),
        Step(LAST_TICKS),
        looks,
        Run(LOOK_BACK),
        Step(LAST_TICKS),
        looks,
        Run(UNGUARDED),
        Step(LAST_TICKS),
    ]);
}

pub const ROAR: Wild = Wild {
    group: ROAR_GROUP,
    scene: &[
        "difficulty normal",
        "effect give @s resistance infinite 3 true",
        "item replace entity @s weapon.offhand with minecraft:shield",
        "fill 5 -60 13 11 -59 13 minecraft:oak_leaves[persistent=true]",
        "setblock 8 -60 8 minecraft:stone",
        "tp @s 8.5 -59 8.5 0 0",
    ],
    masked: None,
    mobs: &[r#"summon ravager 8.5 -60 18.5 {UUID:[I;9,9,48,1],PersistenceRequired:1b,Rotation:[180f,0f],Tags:["wild"]}"#],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003000000001 Pos"],
    script: play_roar,
};

const SOUTH: [f32; 2] = [0.0, 0.0];

pub const DAYLIGHT: Wild = Wild {
    group: DAYLIGHT_GROUP,
    scene: &["time set 6000", "tp @s 8.5 -60 8.5 180 0"],
    masked: None,
    mobs: &[r#"summon enderman 8.5 -60 20.5 {UUID:[I;9,9,49,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &["data get entity 00000009-0000-0009-0000-003100000001 Pos"],
    script: play_daylight,
};

const DAYLIGHT_TICKS: u64 = 320;

pub const BLINK: Wild = Wild {
    group: BLINK_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true", "tp @s 8.5 -60 8.5 0 -17.2"],
    masked: None,
    mobs: &[r#"summon enderman 8.5 -60 11.5 {UUID:[I;9,9,59,1],PersistenceRequired:1b,Rotation:[180f,0f],Tags:["wild"]}"#],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003b00000001 Pos"],
    script: play_blink,
};

fn play_blink(session: &mut Session) {
    play_steps(session, &BLINK, &[FIRST_TICKS], LAST_TICKS);
}

pub const EGGS: Wild = Wild {
    group: EGGS_GROUP,
    scene: &[
        "difficulty hard",
        "time set 18000",
        "effect give @s resistance infinite 3 true",
        r#"setblock 4 -60 14 dispenser[facing=north]{Items:[{Slot:0b,id:"minecraft:zombie_villager_spawn_egg",count:1,components:{"minecraft:entity_data":{id:"minecraft:zombie_villager",VillagerData:{profession:"minecraft:farmer",level:1},Tags:["wild"]},"minecraft:villager/variant":"minecraft:desert"}}]}"#,
        r#"setblock 8 -60 14 dispenser[facing=north]{Items:[{Slot:0b,id:"minecraft:zombie_villager_spawn_egg",count:1,components:{"minecraft:entity_data":{id:"minecraft:zombie_villager",VillagerData:{profession:"minecraft:farmer",level:1},Tags:["wild"]},"minecraft:villager/variant":"minecraft:snow"}}]}"#,
        r#"setblock 12 -60 14 dispenser[facing=north]{Items:[{Slot:0b,id:"minecraft:zombie_villager_spawn_egg",count:1,components:{"minecraft:entity_data":{id:"minecraft:zombie_villager",VillagerData:{profession:"minecraft:farmer",level:1},Tags:["wild"]},"minecraft:villager/variant":"minecraft:swamp"}}]}"#,
        "setblock 4 -60 15 redstone_block",
        "setblock 8 -60 15 redstone_block",
        "setblock 12 -60 15 redstone_block",
    ],
    masked: None,
    mobs: &[],
    looks: &[
        r#"tellraw @s {"nbt":"VillagerData","entity":"@e[type=zombie_villager]"}"#,
        r#"tellraw @s {"nbt":"IsBaby","entity":"@e[type=zombie_villager]"}"#,
        r#"tellraw @s {"nbt":"equipment","entity":"@e[type=zombie_villager]"}"#,
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=zombie_villager]"}"#,
        "data get entity @s Health",
    ],
    script: play_eggs,
};

pub const TRIDENT: Wild = Wild {
    group: TRIDENT_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[r#"summon drowned 8.5 -60 20.5 {UUID:[I;9,9,62,1],PersistenceRequired:1b,equipment:{mainhand:{id:"minecraft:trident"}},Tags:["wild"]}"#],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003e00000001 Pos"],
    script: play_trident,
};

fn play_trident(session: &mut Session) {
    play_steps(session, &TRIDENT, &[FIRST_TICKS], LAST_TICKS);
}

pub const HOLD: Wild = Wild {
    group: HOLD_GROUP,
    scene: &["difficulty normal", "time set 1000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon pillager 6.5 -60 28.5 {UUID:[I;9,9,63,1],PersistenceRequired:1b,Patrolling:1b,Tags:["wild"]}"#,
        r#"summon vindicator 10.5 -60 28.5 {UUID:[I;9,9,63,2],PersistenceRequired:1b,Patrolling:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-003f00000001 Pos",
        "data get entity 00000009-0000-0009-0000-003f00000002 Pos",
    ],
    script: play_hold,
};

const STEP_CLOSER: &[&str] = &["tp @s 8.5 -60 19.5 0 0"];

fn play_hold(session: &mut Session) {
    use Act::{Run, Step};
    let looks = Run(HOLD.looks);
    play_acts(session, &HOLD, &[Step(FIRST_TICKS), looks, Run(STEP_CLOSER), Step(LAST_TICKS), looks, Step(LAST_TICKS), looks]);
}

pub const FADING: Wild = Wild {
    group: FADING_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon vex 8.5 -57 18.5 {UUID:[I;9,9,64,1],PersistenceRequired:1b,life_ticks:40,Tags:["wild"]}"#,
        r#"summon vex 12.5 -56 20.5 {UUID:[I;9,9,64,2],PersistenceRequired:1b,life_ticks:200,bound_pos:[I;12,-58,20],Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-004000000001 Health",
        "data get entity 00000009-0000-0009-0000-004000000002 life_ticks",
    ],
    script: play_fading,
};

const FADING_TICKS: u64 = 160;

fn play_fading(session: &mut Session) {
    play_steps(session, &FADING, &[FIRST_TICKS, FADING_TICKS], FADING_TICKS);
}

pub const TRUST: Wild = Wild {
    group: TRUST_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon fox 10.5 -60 10.5 {UUID:[I;9,9,65,1],PersistenceRequired:1b,Trusted:[[I;-982590778,288635462,-1486187044,-1744291595]],Tags:["wild"]}"#,
        r#"summon zombie 8.5 -60 18.5 {UUID:[I;9,9,65,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-004100000001 Pos",
        "data get entity 00000009-0000-0009-0000-004100000002 Health",
    ],
    script: play_trust,
};

const TRUST_TICKS: u64 = 160;

fn play_trust(session: &mut Session) {
    play_steps(session, &TRUST, &[FIRST_TICKS, TRUST_TICKS], LAST_TICKS);
}

pub const SNEEZE: Wild = Wild {
    group: SNEEZE_GROUP,
    scene: &["time set 1000", "gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon panda 6.5 -60 14.5 {UUID:[I;9,9,66,1],Age:-24000,MainGene:"weak",HiddenGene:"weak",Tags:["wild"]}"#,
        r#"summon panda 8.5 -60 16.5 {UUID:[I;9,9,66,2],Age:-24000,MainGene:"weak",HiddenGene:"weak",Tags:["wild"]}"#,
        r#"summon panda 10.5 -60 14.5 {UUID:[I;9,9,66,3],Age:-24000,MainGene:"weak",HiddenGene:"weak",Tags:["wild"]}"#,
        r#"summon panda 12.5 -60 18.5 {UUID:[I;9,9,66,4],MainGene:"normal",HiddenGene:"normal",Tags:["wild"]}"#,
    ],
    looks: &["tellraw @s {\"nbt\":\"Pos\",\"entity\":\"@e[type=panda]\"}"],
    script: play_sneeze,
};

const SNEEZE_TICKS: u64 = 300;

fn play_sneeze(session: &mut Session) {
    play_steps(session, &SNEEZE, &[SNEEZE_TICKS, SNEEZE_TICKS], LAST_TICKS);
}

pub const GRUMPY: Wild = Wild {
    group: GRUMPY_GROUP,
    scene: &["difficulty normal", "time set 1000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon panda 8.5 -60 14.5 {UUID:[I;9,9,67,1],MainGene:"aggressive",HiddenGene:"aggressive",Tags:["wild"]}"#,
        r#"summon panda 12.5 -60 16.5 {UUID:[I;9,9,67,2],MainGene:"aggressive",HiddenGene:"aggressive",Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "tellraw @s {\"nbt\":\"Pos\",\"entity\":\"@e[type=panda]\"}"],
    script: play_grumpy,
};

const PROVOKE: &[&str] = &["damage 00000009-0000-0009-0000-004300000001 1 minecraft:player_attack by @s"];

fn play_grumpy(session: &mut Session) {
    use Act::{Run, Step};
    let looks = Run(GRUMPY.looks);
    play_acts(session, &GRUMPY, &[Step(FIRST_TICKS), looks, Run(PROVOKE), Step(LAST_TICKS), looks, Step(LAST_TICKS), looks]);
}

pub const LURE: Wild = Wild {
    group: LURE_GROUP,
    scene: &["time set 1000", "gamemode creative", "item replace entity @s weapon.mainhand with minecraft:slime_ball"],
    masked: None,
    mobs: &[
        r#"summon sulfur_cube 8.5 -60 15.5 {UUID:[I;9,9,68,1],PersistenceRequired:1b,Age:-24000,Tags:["wild"]}"#,
        r#"summon sulfur_cube 3.5 -60 12.5 {UUID:[I;9,9,68,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-004400000001 Pos",
        "data get entity 00000009-0000-0009-0000-004400000002 Pos",
    ],
    script: play_lure,
};

const SWAP_LURE: &[&str] = &["item replace entity @s weapon.mainhand with minecraft:mud"];

fn play_lure(session: &mut Session) {
    use Act::{Run, Step};
    let looks = Run(LURE.looks);
    play_acts(session, &LURE, &[Step(FIRST_TICKS), looks, Run(SWAP_LURE), Step(FIRST_TICKS), looks]);
}

pub const MIMIC: Wild = Wild {
    group: MIMIC_GROUP,
    scene: &["time set 1000", "gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon zombie 4.5 -60 16.5 {UUID:[I;9,9,69,1],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon creeper 12.5 -60 16.5 {UUID:[I;9,9,69,2],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon spider 8.5 -60 20.5 {UUID:[I;9,9,69,3],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon parrot 6.5 -60 12.5 {UUID:[I;9,9,69,4],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon parrot 10.5 -60 12.5 {UUID:[I;9,9,69,5],PersistenceRequired:1b,Variant:2,Tags:["wild"]}"#,
        r#"summon parrot 8.5 -60 14.5 {UUID:[I;9,9,69,6],PersistenceRequired:1b,Variant:4,Tags:["wild"]}"#,
    ],
    looks: &["tellraw @s {\"nbt\":\"Pos\",\"entity\":\"@e[type=parrot]\"}"],
    script: play_mimic,
};

const MIMIC_TICKS: u64 = 300;

fn play_mimic(session: &mut Session) {
    play_steps(session, &MIMIC, &[MIMIC_TICKS, MIMIC_TICKS], MIMIC_TICKS);
}

pub const BULLETS: Wild = Wild {
    group: BULLETS_GROUP,
    scene: &["difficulty normal", "time set 1000", "effect give @s resistance infinite 4 true"],
    masked: None,
    mobs: &[
        r#"summon shulker 8.5 -60 14.5 {UUID:[I;9,9,70,1],Tags:["wild"]}"#,
        r#"summon giant 20.5 -60 20.5 {UUID:[I;9,9,70,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        r#"data get entity @s active_effects[{id:"minecraft:levitation"}]"#,
        r#"data get entity @s active_effects[{id:"minecraft:resistance"}].duration"#,
        "data get entity 00000009-0000-0009-0000-004600000001 Peek",
        "data get entity 00000009-0000-0009-0000-004600000002 Pos",
    ],
    script: play_bullets,
};

fn play_bullets(session: &mut Session) {
    play_steps(session, &BULLETS, &[FIRST_TICKS], LAST_TICKS);
}

pub const SHOULDER: Wild = Wild {
    group: SHOULDER_GROUP,
    scene: &["difficulty normal", "time set 1000", "effect give @s resistance infinite 4 true"],
    masked: None,
    mobs: &[
        r#"summon parrot 10.5 -60 10.5 {UUID:[I;9,9,73,1],PersistenceRequired:1b,Variant:1,Tags:["wild"]}"#,
        r#"summon parrot 6.5 -60 11.5 {UUID:[I;9,9,73,2],PersistenceRequired:1b,Variant:3,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s ShoulderEntityLeft",
        "data get entity @s ShoulderEntityRight",
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=parrot]"}"#,
    ],
    script: play_shoulder,
};

const ADOPT: &[&str] = &["execute as @e[type=parrot] run data modify entity @s Owner set from entity @p UUID"];
const SHAKE_OFF: &str = "damage @s 1 minecraft:generic";
const SHOULDER_KILL: &[&str] = &["kill @e[tag=wild]", "kill @e[type=parrot]"];
const PERCH_LEFT: &[&str] = &["tp 00000009-0000-0009-0000-004900000001 @s"];
const PERCH_RIGHT: &[&str] = &["tp 00000009-0000-0009-0000-004900000002 @s"];
const SHOULDER_TICKS: u64 = 300;
const PERCH_TICKS: u64 = 40;

fn play_shoulder(session: &mut Session) {
    use Act::{InPhase, Run, Step};
    play_acts_killing(
        session,
        &SHOULDER,
        &[
            Run(ADOPT),
            Step(SHOULDER_TICKS),
            Run(PERCH_LEFT),
            Step(PERCH_TICKS),
            Run(PERCH_RIGHT),
            Step(PERCH_TICKS),
            Run(SHOULDER.looks),
            InPhase(SHAKE_OFF),
            Step(LAST_TICKS),
            Run(SHOULDER.looks),
        ],
        SHOULDER_KILL,
    );
}

pub const SPLIT: Wild = Wild {
    group: SPLIT_GROUP,
    scene: &["difficulty normal", "time set 1000", "gamemode creative", "team add guards"],
    masked: None,
    mobs: &[
        r#"summon shulker 8.5 -60 14.5 {UUID:[I;9,9,74,1],Tags:["wild"]}"#,
        r#"summon shulker 12.5 -60 20.5 {UUID:[I;9,9,74,2],Peek:100b,Color:4b,Tags:["wild"]}"#,
        r#"summon shulker 30.5 -60 30.5 {UUID:[I;9,9,74,3],Health:10f,Tags:["wild","weak"]}"#,
    ],
    looks: &[
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=shulker]"}"#,
        r#"tellraw @s {"nbt":"Color","entity":"@e[type=shulker]"}"#,
        "data get entity 00000009-0000-0009-0000-004a00000002 Health",
    ],
    script: play_split,
};

const GUARD: &[&str] = &["team join guards 00000009-0000-0009-0000-004a00000001"];
const WEAKEN: &[&str] = &["damage 00000009-0000-0009-0000-004a00000003 1 minecraft:generic", "data get entity 00000009-0000-0009-0000-004a00000003 Pos"];
const SPLIT_TICKS: u64 = 200;
const HURT_TICKS: u64 = 11;

fn play_split(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(
        session,
        &SPLIT,
        &[
            Run(GUARD),
            Step(SPLIT_TICKS),
            Run(SPLIT.looks),
            Step(SPLIT_TICKS),
            Run(SPLIT.looks),
            Run(WEAKEN),
            Step(HURT_TICKS),
            Run(WEAKEN),
            Step(HURT_TICKS),
            Run(WEAKEN),
            Step(HURT_TICKS),
            Run(WEAKEN),
            Step(HURT_TICKS),
            Run(WEAKEN),
        ],
    );
}

pub const CARAVAN: Wild = Wild {
    group: CARAVAN_GROUP,
    scene: &["time set 1000", "gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon llama 8.5 -60 12.5 {UUID:[I;9,9,75,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon llama 12.5 -60 18.5 {UUID:[I;9,9,75,2],PersistenceRequired:1b,Variant:1,Tags:["wild"]}"#,
        r#"summon trader_llama 4.5 -60 19.5 {UUID:[I;9,9,75,3],PersistenceRequired:1b,Variant:2,Tags:["wild"]}"#,
    ],
    looks: &[
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=llama]"}"#,
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=trader_llama]"}"#,
        "data get entity 00000009-0000-0009-0000-004b00000001 leash",
    ],
    script: play_caravan,
};

const HITCH: &[&str] = &["data modify entity 00000009-0000-0009-0000-004b00000001 leash.UUID set from entity @p UUID"];
const CARAVAN_TICKS: u64 = 200;

fn play_caravan(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(session, &CARAVAN, &[Run(HITCH), Step(CARAVAN_TICKS), Run(CARAVAN.looks), Step(CARAVAN_TICKS), Run(CARAVAN.looks)]);
}

pub const CREEP: Wild = Wild {
    group: CREEP_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 4 true", "tp @s 8.5 -60 8.5 0 0"],
    masked: None,
    mobs: &[
        r#"summon creaking 8.5 -60 1.5 {UUID:[I;9,9,76,1],Tags:["wild"]}"#,
        r#"summon creaking 8.5 -60 16.5 {UUID:[I;9,9,76,2],Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-004c00000001 Pos",
        "data get entity 00000009-0000-0009-0000-004c00000002 Pos",
    ],
    script: play_creep,
};

const TURN_AROUND: &[&str] = &["tp @s 8.5 -60 8.5 180 0"];

fn play_creep(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(session, &CREEP, &[Step(FIRST_TICKS), Run(CREEP.looks), Run(TURN_AROUND), Step(LAST_TICKS), Run(CREEP.looks)]);
}

pub const SHY: Wild = Wild {
    group: SHY_GROUP,
    scene: &["time set 1000", "gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon spider 8.5 -60 16.5 {UUID:[I;9,9,77,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon armadillo 10.5 -60 18.5 {UUID:[I;9,9,77,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cave_spider 6.5 -60 19.5 {UUID:[I;9,9,77,3],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-004d00000001 Pos",
        "data get entity 00000009-0000-0009-0000-004d00000002 Pos",
        "data get entity 00000009-0000-0009-0000-004d00000002 state",
        "data get entity 00000009-0000-0009-0000-004d00000003 Pos",
    ],
    script: play_shy,
};

const SCARE: &[&str] = &["damage 00000009-0000-0009-0000-004d00000002 1 minecraft:generic"];

fn play_shy(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(session, &SHY, &[Step(FIRST_TICKS), Run(SHY.looks), Run(SCARE), Step(LAST_TICKS), Run(SHY.looks)]);
}

pub const DREAD: Wild = Wild {
    group: DREAD_GROUP,
    scene: &["difficulty normal", "gamemode creative", "time set 1000"],
    masked: None,
    mobs: &[r#"summon wither 8.5 -56 26.5 {UUID:[I;9,9,78,1],Invul:0,Tags:["wild"]}"#],
    looks: &[
        "data get entity 00000009-0000-0009-0000-004e00000001 Pos",
        "execute if entity @e[type=wither_skull]",
        r#"tellraw @s {"nbt":"dangerous","entity":"@e[type=wither_skull]"}"#,
    ],
    script: |session| play(session, &DREAD),
};

pub const TOW: Wild = Wild {
    group: TOW_GROUP,
    scene: &["time set 1000", "gamemode creative"],
    masked: Some(CAMEL_LAST_POSE_CHANGE_TICK),
    mobs: &[
        r#"summon camel 8.5 -60 13.5 {UUID:[I;9,9,79,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon happy_ghast 4.5 -57 12.5 {UUID:[I;9,9,79,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-004f00000001 Pos",
        "data get entity 00000009-0000-0009-0000-004f00000002 Pos",
        "data get entity 00000009-0000-0009-0000-004f00000001 leash",
        "data get entity 00000009-0000-0009-0000-004f00000002 leash",
    ],
    script: play_tow,
};

const HITCH_BOTH: &[&str] = &[
    "data modify entity 00000009-0000-0009-0000-004f00000001 leash.UUID set from entity @p UUID",
    "data modify entity 00000009-0000-0009-0000-004f00000002 leash.UUID set from entity @p UUID",
];
const WALK_OFF: &[&str] = &["tp @s 8.5 -60 0.5 0 0"];
const TOW_TICKS: u64 = 100;

fn play_tow(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(session, &TOW, &[Run(HITCH_BOTH), Step(TOW_TICKS), Run(TOW.looks), Run(WALK_OFF), Step(TOW_TICKS), Run(TOW.looks)]);
}

pub const VOLLEY: Wild = Wild {
    group: VOLLEY_GROUP,
    scene: &["difficulty normal", "time set 1000", "effect give @s resistance infinite 4 true"],
    masked: None,
    mobs: &[
        r#"summon piglin 8.5 -60 20.5 {UUID:[I;9,9,80,1],PersistenceRequired:1b,IsImmuneToZombification:1b,equipment:{mainhand:{id:"minecraft:crossbow"}},Tags:["wild"]}"#,
        r#"summon piglin_brute 12.5 -60 18.5 {UUID:[I;9,9,80,2],PersistenceRequired:1b,IsImmuneToZombification:1b,equipment:{mainhand:{id:"minecraft:golden_axe"}},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-005000000001 Pos",
        "data get entity 00000009-0000-0009-0000-005000000002 Pos",
        "execute if entity @e[type=arrow]",
    ],
    script: |session| play(session, &VOLLEY),
};

pub const SWOOP: Wild = Wild {
    group: SWOOP_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 2 true"],
    masked: None,
    mobs: &[
        r#"summon phantom 8.5 -50 8.5 {UUID:[I;9,9,85,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cat 40.5 -60 0.5 {NoAI:1b,UUID:[I;9,9,85,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-005500000001 Pos", "data get entity 00000009-0000-0009-0000-005500000001 anchor_pos"],
    script: play_swoop,
};

const CAT_GUARD: &[&str] = &["tp 00000009-0000-0009-0000-005500000002 ~ ~ ~"];
const SWOOP_TICKS: u64 = 200;

fn play_swoop(session: &mut Session) {
    use Act::{Run, Step};
    play_acts(session, &SWOOP, &[Step(SWOOP_TICKS), Run(SWOOP.looks), Run(CAT_GUARD), Step(SWOOP_TICKS), Run(SWOOP.looks)]);
}

pub const HEXES: Wild = Wild {
    group: HEXES_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s minecraft:resistance infinite 4 true"],
    masked: None,
    mobs: &[r#"summon witch 8.5 -60 18.5 {UUID:[I;9,9,87,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        r#"data get entity @s active_effects[{id:"minecraft:resistance"}]"#,
        r#"data get entity @s active_effects[{id:"minecraft:slowness"}]"#,
        r#"data get entity @s active_effects[{id:"minecraft:poison"}]"#,
        r#"data get entity @s active_effects[{id:"minecraft:weakness"}]"#,
        "data get entity 00000009-0000-0009-0000-005700000001 Health",
    ],
    script: |session| play(session, &HEXES),
};

pub const GIFT: Wild = Wild {
    group: GIFT_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon item 12.5 -60 16.5 {UUID:[I;9,9,88,2],Item:{id:"minecraft:diamond",count:1},Tags:["wild"]}"#,
        r#"summon item 4.5 -60 18.5 {UUID:[I;9,9,88,3],Item:{id:"minecraft:diamond",count:2},Tags:["wild"]}"#,
        r#"summon allay 8.5 -59 16.5 {UUID:[I;9,9,88,1],PersistenceRequired:1b,equipment:{mainhand:{id:"minecraft:diamond",count:1}},Brain:{memories:{"minecraft:liked_player":{value:[I;-982590778,288635462,-1486187044,-1744291595]}}},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005800000001 Pos",
        "data get entity 00000009-0000-0009-0000-005800000001 Inventory",
        "clear @s minecraft:diamond 0",
    ],
    script: |session| {
        run(session, GIFT_ALIGN);
        synced_command(session, GIFT_ARMED, GIFT_ALIGNING);
        play(session, &GIFT);
    },
};
const GIFT_ALIGN: &[&str] = &["scoreboard objectives add gift dummy", "scoreboard players set #seven gift 7"];
const GIFT_ARMED: &str = "scoreboard players set #armed gift 1";
const GIFT_ALIGNING: Duration = Duration::from_millis(1500);
pub const GIFT_PROPERTIES: &str = "function-permission-level=3\n";

pub const HIVE: Wild = Wild {
    group: HIVE_GROUP,
    scene: &["setblock 4 -60 4 minecraft:beehive[facing=south]", "setblock 6 -60 6 minecraft:oak_fence", "setblock 10 -60 4 minecraft:poppy"],
    masked: None,
    mobs: &[
        r#"summon bee 4.5 -59.5 5.7 {UUID:[I;9,9,89,1],PersistenceRequired:1b,HasNectar:1b,hive_pos:[I;4,-60,4],flower_pos:[I;10,-60,4],leash:[I;6,-60,6],Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[type=bee]",
        "data get block 4 -60 4",
        "execute if entity @e[type=leash_knot]",
        r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=item]"}"#,
    ],
    script: |session| play_ending(session, &HIVE, SETUP, &[KILL], FROZEN),
};

pub const RAM: Wild = Wild {
    group: RAM_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon goat 8.5 -60 12.5 {UUID:[I;9,9,91,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon sheep 8.5 -60 18.5 {UUID:[I;9,9,91,2],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"data merge entity 00000009-0000-0009-0000-005b00000001 {Brain:{memories:{"minecraft:ram_cooldown_ticks":{value:1},"minecraft:long_jump_cooling_down":{value:1}}}}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005b00000001 Pos",
        "data get entity 00000009-0000-0009-0000-005b00000001 Brain",
        "data get entity 00000009-0000-0009-0000-005b00000002 Pos",
        "data get entity 00000009-0000-0009-0000-005b00000002 Health",
    ],
    script: |session| play_acts(session, &RAM, RAM_ACTS),
};

const RAM_TICKS: u64 = 100;
const RAM_ACTS: &[Act] = &[Act::Step(RAM_TICKS), Act::Run(RAM.looks), Act::Step(RAM_TICKS), Act::Run(RAM.looks), Act::Step(RAM_TICKS), Act::Run(RAM.looks)];

pub const KILLER: Wild = Wild {
    group: KILLER_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon wolf 14.5 -60 14.5 {UUID:[I;9,9,92,1],NoAI:1b,PersistenceRequired:1b,attributes:[{id:"minecraft:max_health",base:200d}],Health:200f,Tags:["wild"]}"#,
        r#"summon rabbit 6.5 -60 14.5 {UUID:[I;9,9,92,2],RabbitType:99,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005c00000001 Health",
        "data get entity 00000009-0000-0009-0000-005c00000002 Pos",
    ],
    script: |session| play(session, &KILLER),
};

pub const FLUTTER: Wild = Wild {
    group: FLUTTER_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[r#"summon allay 12.5 -59 14.5 {UUID:[I;9,9,93,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &["data get entity 00000009-0000-0009-0000-005d00000001 Pos", "data get entity 00000009-0000-0009-0000-005d00000001 Brain"],
    script: |session| play_acts(session, &FLUTTER, FLUTTER_ACTS),
};

const FLUTTER_TICKS: u64 = 100;
const FLUTTER_HURT: &str = "damage 00000009-0000-0009-0000-005d00000001 1 minecraft:generic";
const FLUTTER_ACTS: &[Act] = &[Act::Step(FLUTTER_TICKS), Act::Run(FLUTTER.looks), Act::InPhase(FLUTTER_HURT), Act::Step(FLUTTER_TICKS), Act::Run(FLUTTER.looks)];

pub const DIVE: Wild = Wild {
    group: DIVE_GROUP,
    scene: &["gamemode creative", "fill 2 -63 12 16 -61 26 minecraft:water"],
    masked: None,
    mobs: &[
        r#"summon iron_golem 13.5 -63 23.5 {UUID:[I;9,9,94,1],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon drowned 4.5 -62 14.5 {UUID:[I;9,9,94,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005e00000001 Health",
        "data get entity 00000009-0000-0009-0000-005e00000002 Pos",
        "data get entity 00000009-0000-0009-0000-005e00000002 Motion",
    ],
    script: |session| play_acts(session, &DIVE, DIVE_ACTS),
};

const DIVE_TICKS: u64 = 100;
const DIVE_ACTS: &[Act] = &[Act::Step(DIVE_TICKS), Act::Run(DIVE.looks), Act::Step(DIVE_TICKS), Act::Run(DIVE.looks), Act::Step(DIVE_TICKS), Act::Run(DIVE.looks)];

pub const SNATCH: Wild = Wild {
    group: SNATCH_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon fox 4.5 -60 18.5 {UUID:[I;9,9,95,1],PersistenceRequired:1b,CanPickUpLoot:1b,Tags:["wild"]}"#,
        r#"summon item 7.5 -60 18.5 {UUID:[I;9,9,95,2],Item:{id:"minecraft:chicken",count:1},Tags:["wild"]}"#,
        r#"summon panda 14.5 -60 18.5 {UUID:[I;9,9,95,3],PersistenceRequired:1b,CanPickUpLoot:1b,MainGene:"normal",HiddenGene:"normal",Tags:["wild"]}"#,
        r#"summon item 15.5 -60 18.5 {UUID:[I;9,9,95,4],Item:{id:"minecraft:bamboo",count:1},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005f00000001 Pos",
        "data get entity 00000009-0000-0009-0000-005f00000001 equipment",
        "data get entity 00000009-0000-0009-0000-005f00000003 Pos",
        "data get entity 00000009-0000-0009-0000-005f00000003 equipment",
        "execute if entity @e[type=item]",
    ],
    script: |session| play_steps(session, &SNATCH, &[SNATCH_TICKS], LAST_TICKS),
};

const SNATCH_TICKS: u64 = 160;

pub const FROGSPAWN: Wild = Wild {
    group: FROGSPAWN_GROUP,
    scene: &["fill 10 -61 10 14 -61 14 minecraft:water"],
    masked: None,
    mobs: &[
        r#"summon frog 7.5 -60 12.5 {UUID:[I;9,9,96,1],PersistenceRequired:1b,InLove:600,Tags:["wild"]}"#,
        r#"summon frog 8.5 -60 12.5 {UUID:[I;9,9,96,2],PersistenceRequired:1b,InLove:600,variant:"minecraft:cold",Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-006000000001 Pos",
        "data get entity 00000009-0000-0009-0000-006000000001 Brain",
        "data get entity 00000009-0000-0009-0000-006000000002 Pos",
        "data get entity 00000009-0000-0009-0000-006000000002 Brain",
        "execute if block 10 -61 10 minecraft:water",
    ],
    script: |session| play_acts(session, &FROGSPAWN, FROGSPAWN_ACTS),
};

const FROGSPAWN_TICKS: u64 = 120;
const FROGSPAWN_ACTS: &[Act] = &[
    Act::Step(FROGSPAWN_TICKS),
    Act::Run(FROGSPAWN.looks),
    Act::Step(FROGSPAWN_TICKS),
    Act::Run(FROGSPAWN.looks),
    Act::Step(FROGSPAWN_TICKS),
    Act::Run(FROGSPAWN.looks),
];

pub const MELEE: Wild = Wild {
    group: MELEE_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon iron_golem 14.5 -60 18.5 {UUID:[I;9,9,97,1],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon warden 6.5 -60 18.5 {UUID:[I;9,9,97,2],PersistenceRequired:1b,anger:{suspects:[{uuid:[I;9,9,97,1],anger:150}]},Brain:{memories:{"minecraft:dig_cooldown":{value:{},ttl:1200L}}},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-006100000001 Health",
        "data get entity 00000009-0000-0009-0000-006100000002 Pos",
        "data get entity 00000009-0000-0009-0000-006100000002 anger",
    ],
    script: |session| play_acts(session, &MELEE, MELEE_ACTS),
};

const MELEE_TICKS: u64 = 100;
const MELEE_ACTS: &[Act] = &[Act::Step(MELEE_TICKS), Act::Run(MELEE.looks), Act::Step(MELEE_TICKS), Act::Run(MELEE.looks), Act::Step(MELEE_TICKS), Act::Run(MELEE.looks)];

pub const DIG: Wild = Wild {
    group: DIG_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[r#"summon sniffer 12.5 -60 16.5 {UUID:[I;9,9,98,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        "data get entity 00000009-0000-0009-0000-006200000001 Pos",
        "data get entity 00000009-0000-0009-0000-006200000001 Brain",
        r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    ],
    script: |session| play_acts(session, &DIG, DIG_ACTS),
};

const DIG_TICKS: u64 = 120;
const DIG_ACTS: &[Act] = &[Act::Step(DIG_TICKS), Act::Run(DIG.looks), Act::Step(DIG_TICKS), Act::Run(DIG.looks), Act::Step(DIG_TICKS), Act::Run(DIG.looks)];

pub const HEED: Wild = Wild {
    group: HEED_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon warden 6.5 -60 18.5 {UUID:[I;9,9,99,1],PersistenceRequired:1b,Brain:{memories:{"minecraft:dig_cooldown":{value:{},ttl:1200L}}},Tags:["wild"]}"#,
        r#"summon snowball 16.5 -55 22.5 {UUID:[I;9,9,99,2],Motion:[0.0d,-0.5d,0.0d]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-006300000001 Pos", "data get entity 00000009-0000-0009-0000-006300000001 Brain"],
    script: |session| play_acts(session, &HEED, HEED_ACTS),
};

const HEED_TICKS: u64 = 100;
const HEED_ACTS: &[Act] = &[Act::Step(HEED_TICKS), Act::Run(HEED.looks), Act::Step(HEED_TICKS), Act::Run(HEED.looks)];

pub const SURFACE: Wild = Wild {
    group: SURFACE_GROUP,
    scene: &[
        "time set 6000",
        "difficulty normal",
        "effect give @s resistance infinite 3 true",
        "fill 3 -63 13 7 -53 17 minecraft:glass",
        "fill 4 -63 14 6 -53 16 minecraft:water",
        "tp @s 5.5 -53.5 15.5 0 0",
    ],
    masked: None,
    mobs: &[r#"summon drowned 5.5 -63 15.5 {UUID:[I;9,9,100,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-006400000001 Pos",
        "data get entity 00000009-0000-0009-0000-006400000001 Motion",
    ],
    script: |session| play_acts(session, &SURFACE, SURFACE_ACTS),
};

const SURFACE_TICKS: u64 = 60;
const SURFACE_ACTS: &[Act] = &[
    Act::Step(SURFACE_TICKS),
    Act::Run(SURFACE.looks),
    Act::Step(SURFACE_TICKS),
    Act::Run(SURFACE.looks),
    Act::Step(SURFACE_TICKS),
    Act::Run(SURFACE.looks),
];

pub const WORRIED: Wild = Wild {
    group: WORRIED_GROUP,
    scene: &["time set 6000", "gamemode creative", "fill 14 -61 16 16 -61 18 minecraft:water"],
    masked: None,
    mobs: &[
        r#"summon panda 8.5 -60 16.5 {UUID:[I;9,9,101,1],PersistenceRequired:1b,MainGene:"worried",HiddenGene:"worried",Tags:["wild"]}"#,
        r#"summon panda 15.5 -61 17.5 {UUID:[I;9,9,101,2],PersistenceRequired:1b,MainGene:"worried",HiddenGene:"worried",Tags:["wild"]}"#,
        r#"summon panda 4.5 -60 20.5 {UUID:[I;9,9,101,3],PersistenceRequired:1b,MainGene:"normal",HiddenGene:"normal",Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-006500000001 Pos",
        "data get entity 00000009-0000-0009-0000-006500000002 Pos",
        "data get entity 00000009-0000-0009-0000-006500000003 Pos",
    ],
    script: |session| play_acts(session, &WORRIED, WORRIED_ACTS),
};

const WORRIED_TICKS: u64 = 80;
const THUNDER: &[&str] = &["weather thunder"];
const CLEAR_SKY: &[&str] = &["weather clear"];
const WORRIED_ACTS: &[Act] = &[
    Act::Step(WORRIED_TICKS),
    Act::Run(WORRIED.looks),
    Act::Run(THUNDER),
    Act::Step(WORRIED_TICKS),
    Act::Run(WORRIED.looks),
    Act::Run(CLEAR_SKY),
    Act::Step(WORRIED_TICKS),
    Act::Run(WORRIED.looks),
];

pub const STUCK: Wild = Wild {
    group: STUCK_GROUP,
    scene: &[
        "gamemode creative",
        "setblock 20 -60 4 minecraft:pale_oak_log[axis=y]",
        "setblock 20 -58 4 minecraft:pale_oak_log[axis=y]",
        "fill 23 -60 3 25 -57 5 minecraft:stone",
        "fill 24 -60 4 24 -57 4 minecraft:air",
    ],
    masked: None,
    mobs: &[r#"summon creaking 24.5 -60 4.5 {UUID:[I;9,9,102,1],PersistenceRequired:1b,home_pos:[I;20,-59,4],Tags:["wild"]}"#],
    looks: &["execute if entity 00000009-0000-0009-0000-006600000001", "data get block 20 -59 4"],
    script: |session| play_acts(session, &STUCK, STUCK_ACTS),
};

const STUCK_HEART: &[&str] = &["setblock 20 -59 4 minecraft:creaking_heart[axis=y,creaking_heart_state=dormant,natural=true]{creaking:[I;9,9,102,1]}"];
const STEP_INSIDE: &[&str] = &["tp @s 24.5 -60 4.5 0 0"];
const STUCK_TICKS: u64 = 40;
const TRAPPED_TICKS: u64 = 160;
const STUCK_ACTS: &[Act] = &[
    Act::Run(STUCK_HEART),
    Act::Step(STUCK_TICKS),
    Act::Run(STUCK.looks),
    Act::Run(STEP_INSIDE),
    Act::Step(TRAPPED_TICKS),
    Act::Run(STUCK.looks),
    Act::Step(STUCK_TICKS),
    Act::Run(STUCK.looks),
];

pub const PIKE: Wild = Wild {
    group: PIKE_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 4 true"],
    masked: None,
    mobs: &[
        r#"summon piglin_brute 12.5 -60 20.5 {UUID:[I;9,9,103,1],PersistenceRequired:1b,IsImmuneToZombification:1b,equipment:{mainhand:{id:"minecraft:golden_spear"}},Tags:["wild"]}"#,
        r#"summon piglin 4.5 -60 22.5 {UUID:[I;9,9,103,2],PersistenceRequired:1b,IsImmuneToZombification:1b,equipment:{mainhand:{id:"minecraft:golden_spear"}},Tags:["wild"]}"#,
        r#"summon zombie 16.5 -60 24.5 {UUID:[I;9,9,103,3],PersistenceRequired:1b,CanBreakDoors:0b,equipment:{mainhand:{id:"minecraft:iron_spear"}},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-006700000001 Pos",
        "data get entity 00000009-0000-0009-0000-006700000002 Pos",
        "data get entity 00000009-0000-0009-0000-006700000002 Brain",
        "data get entity 00000009-0000-0009-0000-006700000003 Pos",
    ],
    script: |session| play(session, &PIKE),
};

pub const CRAMPED: Wild = Wild {
    group: CRAMPED_GROUP,
    scene: &[
        "gamemode creative",
        "fill 2 -61 12 16 -47 26 minecraft:glass hollow",
        "fill 8 -60 18 10 -48 20 minecraft:stone",
        "fill 3 -54 23 15 -54 25 minecraft:stone",
    ],
    masked: None,
    mobs: &[r#"summon ghast 5.5 -57 15.5 {UUID:[I;9,9,104,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &["data get entity 00000009-0000-0009-0000-006800000001 Pos", "data get entity 00000009-0000-0009-0000-006800000001 Motion"],
    script: |session| play_acts(session, &CRAMPED, CRAMPED_ACTS),
};

const CRAMPED_TICKS: u64 = 120;
const CRAMPED_ACTS: &[Act] = &[
    Act::Step(CRAMPED_TICKS),
    Act::Run(CRAMPED.looks),
    Act::Step(CRAMPED_TICKS),
    Act::Run(CRAMPED.looks),
    Act::Step(CRAMPED_TICKS),
    Act::Run(CRAMPED.looks),
];

pub const HOP: Wild = Wild {
    group: HOP_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 4 true", "scoreboard objectives add hop dummy"],
    masked: None,
    mobs: &[
        r#"summon zombie 8.5 -60 2.5 {UUID:[I;9,9,105,1],NoAI:1b,Silent:1b,PersistenceRequired:1b,equipment:{feet:{id:"minecraft:leather_boots",components:{"minecraft:enchantments":{"hop:hop":1}}}},Tags:["wild"]}"#,
        r#"summon zombie 8.5 -60 18.5 {UUID:[I;9,9,105,2],PersistenceRequired:1b,CanBreakDoors:0b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity @s Pos",
        "data get entity 00000009-0000-0009-0000-006900000002 Pos",
        "data get entity 00000009-0000-0009-0000-006900000002 Rotation",
    ],
    script: |session| play_acts_killing(session, &HOP, HOP_ACTS, HOP_KILL),
};

const HOP_TICKS: u64 = 30;
const HOP_EAST: &[&str] = &["scoreboard players set #go hop 1"];
const HOP_WEST: &[&str] = &["scoreboard players set #go hop 2"];
const HOP_KILL: &[&str] = &["kill @e[tag=wild]", "scoreboard objectives remove hop"];
const HOP_ACTS: &[Act] = &[
    Act::Step(HOP_TICKS),
    Act::Run(HOP.looks),
    Act::Run(HOP_EAST),
    Act::Step(HOP_TICKS),
    Act::Run(HOP.looks),
    Act::Run(HOP_WEST),
    Act::Step(HOP_TICKS),
    Act::Run(HOP.looks),
    Act::Run(HOP_EAST),
    Act::Step(HOP_TICKS),
    Act::Run(HOP.looks),
];

pub const WINGS: Wild = Wild {
    group: WINGS_GROUP,
    scene: &["gamemode creative", "gamerule mob_griefing false"],
    masked: None,
    mobs: &[r#"summon ender_dragon 20.5 -30 20.5 {UUID:[I;9,9,106,1],DragonPhase:0,PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        "data get entity 00000009-0000-0009-0000-006a00000001 Pos",
        "data get entity 00000009-0000-0009-0000-006a00000001 DragonPhase",
        "data get entity 00000009-0000-0009-0000-006a00000001 Motion",
    ],
    script: |session| play_acts(session, &WINGS, WINGS_ACTS),
};

const WINGS_TICKS: u64 = 100;
const WINGS_ACTS: &[Act] = &[
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(WINGS.looks),
];

pub const STRAFE: Wild = Wild {
    group: STRAFE_GROUP,
    scene: &["difficulty normal", "effect give @s resistance infinite 4 true", "gamerule mob_griefing false"],
    masked: None,
    mobs: &[r#"summon ender_dragon 20.5 -30 20.5 {UUID:[I;9,9,107,1],DragonPhase:0,PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        "data get entity @s Health",
        "data get entity 00000009-0000-0009-0000-006b00000001 Pos",
        "data get entity 00000009-0000-0009-0000-006b00000001 DragonPhase",
    ],
    script: |session| play_acts(session, &STRAFE, STRAFE_ACTS),
};

const STRAFE_ACTS: &[Act] = &[
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
    Act::Step(WINGS_TICKS),
    Act::Run(STRAFE.looks),
];

pub const SIEGE: Wild = Wild {
    group: SIEGE_GROUP,
    scene: &["gamemode creative", "function siege:village", "gamerule advance_time true", "gamerule spawn_mobs true", "difficulty normal"],
    masked: None,
    mobs: &[
        r#"summon villager 12.5 -60 8.5 {UUID:[I;9,9,108,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon villager 41.5 -60 9.5 {UUID:[I;9,9,108,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow -10.5 -60 -40.5 {UUID:[I;9,9,108,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -8.5 -60 -40.5 {UUID:[I;9,9,108,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -6.5 -60 -40.5 {UUID:[I;9,9,108,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -4.5 -60 -40.5 {UUID:[I;9,9,108,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -2.5 -60 -40.5 {UUID:[I;9,9,108,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 0.5 -60 -40.5 {UUID:[I;9,9,108,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 2.5 -60 -40.5 {UUID:[I;9,9,108,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 -40.5 {UUID:[I;9,9,108,10],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 6.5 -60 -40.5 {UUID:[I;9,9,108,11],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 8.5 -60 -40.5 {UUID:[I;9,9,108,12],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &["execute if entity @e[type=zombie]", "execute if entity @e[type=villager]"],
    script: |session| play_acts_ending(session, &SIEGE, SIEGE_ACTS, SIEGE_KILL, &[SIEGE_SETTLE]),
};

pub const SIEGE_FAR: FarSpawning = FarSpawning {
    wild: &SIEGE,
    entities: "world/dimensions/minecraft/overworld/entities",
    forced: &["forceload add -48 -48 63 63"],
    dimension: "minecraft:overworld",
    chunks: [[-3, 3], [-3, 3]],
};

const SIEGE_SETTLE: &[&str] = &["fill -48 -64 -48 63 -64 63 minecraft:stone replace minecraft:bedrock", "save-all flush"];

pub const TRADER: Wild = Wild {
    group: TRADER_GROUP,
    scene: &["gamemode creative", "time set noon", "gamerule spawn_mobs true", "tick rate 1000"],
    masked: None,
    mobs: &[
        r#"summon cow -10.5 -60 -40.5 {UUID:[I;9,9,109,1],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -8.5 -60 -40.5 {UUID:[I;9,9,109,2],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -6.5 -60 -40.5 {UUID:[I;9,9,109,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -4.5 -60 -40.5 {UUID:[I;9,9,109,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -2.5 -60 -40.5 {UUID:[I;9,9,109,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 0.5 -60 -40.5 {UUID:[I;9,9,109,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 2.5 -60 -40.5 {UUID:[I;9,9,109,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 -40.5 {UUID:[I;9,9,109,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 6.5 -60 -40.5 {UUID:[I;9,9,109,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 8.5 -60 -40.5 {UUID:[I;9,9,109,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[type=wandering_trader]",
        "execute if entity @e[type=trader_llama]",
        "data get entity @e[type=wandering_trader,limit=1] DespawnDelay",
        "data get entity @e[type=wandering_trader,limit=1] wander_target",
        "data get entity @e[type=wandering_trader,limit=1] Pos",
    ],
    script: |session| play_acts_ending(session, &TRADER, TRADER_ACTS, TRADER_KILL, &[TRADER_SETTLE]),
};

pub const TRADER_FAR: FarSpawning = FarSpawning {
    wild: &TRADER,
    entities: "world/dimensions/minecraft/overworld/entities",
    forced: &["forceload add -64 -64 79 79"],
    dimension: "minecraft:overworld",
    chunks: [[-4, 4], [-4, 4]],
};

const TRADER_WAIT_TICKS: u64 = 2_000;
const BEFORE_TRADER_TICKS: u64 = 1_990;
const TRADER_ARRIVAL_TICKS: u64 = 20;
const TRADER_WALK_TICKS: u64 = 300;
const TRADER_KILL: &[&str] = &["gamerule spawn_mobs false", "kill @e[type=!player]"];
const NORMAL_RATE: &[&str] = &["tick rate 20"];
const TRADER_SETTLE: &[&str] = &["kill @e[type=item]", "fill -64 -64 -64 79 -64 79 minecraft:stone replace minecraft:bedrock", "save-all flush"];
const TRADER_WAIT: Act = Act::Step(TRADER_WAIT_TICKS);

pub const PROTECTOR: Wild = Wild {
    group: PROTECTOR_GROUP,
    scene: &[
        "gamemode creative",
        "time set midnight",
        "setblock 20 -60 20 minecraft:pale_oak_log[axis=y]",
        "setblock 20 -58 20 minecraft:pale_oak_log[axis=y]",
        "setblock 20 -59 20 minecraft:creaking_heart[axis=y,natural=true]",
        "gamerule spawn_mobs true",
        "difficulty normal",
    ],
    masked: None,
    mobs: &[
        r#"summon cow -10.5 -60 -40.5 {UUID:[I;9,9,110,1],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -8.5 -60 -40.5 {UUID:[I;9,9,110,2],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -6.5 -60 -40.5 {UUID:[I;9,9,110,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -4.5 -60 -40.5 {UUID:[I;9,9,110,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow -2.5 -60 -40.5 {UUID:[I;9,9,110,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 0.5 -60 -40.5 {UUID:[I;9,9,110,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 2.5 -60 -40.5 {UUID:[I;9,9,110,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 -40.5 {UUID:[I;9,9,110,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 6.5 -60 -40.5 {UUID:[I;9,9,110,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 8.5 -60 -40.5 {UUID:[I;9,9,110,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if block 20 -59 20 minecraft:creaking_heart[creaking_heart_state=awake]",
        "execute if entity @e[type=creaking]",
        "data get entity @e[type=creaking,limit=1] Pos",
        "data get entity @e[type=creaking,limit=1] home_pos",
    ],
    script: |session| play_acts_ending(session, &PROTECTOR, PROTECTOR_ACTS, PROTECTOR_KILL, &[PROTECTOR_SETTLE]),
};

pub const SUMMON: Wild = Wild {
    group: SUMMON_GROUP,
    scene: &[
        "gamemode creative",
        "difficulty normal",
        "setblock 16 -60 8 minecraft:sculk_shrieker[can_summon=true]",
        "setblock 18 -60 8 minecraft:sculk_sensor",
    ],
    masked: None,
    mobs: &[],
    looks: &[
        "execute if entity @e[type=warden]",
        "data get entity @e[type=warden,limit=1] Pos",
        "data get entity @s warden_spawn_tracker.warning_level",
    ],
    script: |session| play_acts_killing(session, &SUMMON, SUMMON_ACTS, SUMMON_KILL),
};

pub const STOMP: Wild = Wild {
    group: STOMP_GROUP,
    scene: &[
        "gamemode creative",
        "time set midnight",
        "difficulty normal",
        "fill 9 -61 9 21 -56 21 minecraft:glass hollow",
        "fill 10 -61 10 20 -61 20 minecraft:sand",
        "setblock 17 -60 17 minecraft:turtle_egg[eggs=3]",
        "setblock 12 -60 18 minecraft:turtle_egg[eggs=1]",
        "setblock 18 -60 11 minecraft:turtle_egg[eggs=4]",
    ],
    masked: None,
    mobs: &[r#"summon zombie 14.5 -60 14.5 {UUID:[I;9,9,112,1],PersistenceRequired:1b,Tags:["wild"]}"#],
    looks: &[
        "data get entity 00000009-0000-0009-0000-007000000001 Pos",
        "execute if block 17 -60 17 minecraft:turtle_egg",
        "execute if block 12 -60 18 minecraft:turtle_egg",
        "execute if block 18 -60 11 minecraft:turtle_egg",
    ],
    script: |session| play_acts_killing(session, &STOMP, STOMP_ACTS, STOMP_KILL),
};

pub const CRACK: Wild = Wild {
    group: CRACK_GROUP,
    scene: &[
        "gamemode creative",
        "time set midnight",
        "difficulty normal",
        "setblock 10 -60 12 minecraft:turtle_egg[eggs=1]",
        "setblock 12 -60 12 minecraft:turtle_egg[eggs=1]",
        "setblock 14 -60 12 minecraft:turtle_egg[eggs=1]",
        "setblock 16 -60 12 minecraft:turtle_egg[eggs=1]",
        "setblock 18 -60 12 minecraft:turtle_egg[eggs=2]",
        "setblock 20 -60 12 minecraft:turtle_egg[eggs=3]",
        "setblock 22 -60 12 minecraft:turtle_egg[eggs=4]",
        "setblock 24 -60 12 minecraft:turtle_egg[eggs=4]",
    ],
    masked: None,
    mobs: &[
        r#"summon cow 10.5 -56 12.5 {UUID:[I;9,9,113,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 12.5 -56 12.5 {UUID:[I;9,9,113,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 14.5 -56 12.5 {UUID:[I;9,9,113,3],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 16.5 -56 12.5 {UUID:[I;9,9,113,4],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 18.5 -56 12.5 {UUID:[I;9,9,113,5],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 20.5 -56 12.5 {UUID:[I;9,9,113,6],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 22.5 -56 12.5 {UUID:[I;9,9,113,7],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon cow 24.5 -56 12.5 {UUID:[I;9,9,113,8],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["execute if block 24 -60 12 minecraft:turtle_egg[eggs=4]", "execute if block 22 -60 12 minecraft:turtle_egg[eggs=4]"],
    script: |session| play_acts_killing(session, &CRACK, CRACK_ACTS, CRACK_KILL),
};

pub const RIDE: Wild = Wild {
    group: RIDE_GROUP,
    scene: &[
        "gamemode creative",
        "time set noon",
        "fill 10 -60 12 16 -58 18 minecraft:glass hollow",
        "fill 11 -58 13 15 -58 17 minecraft:air",
    ],
    masked: None,
    mobs: &[
        r#"summon piglin 11.5 -59 13.5 {UUID:[I;9,9,114,1],IsBaby:1b,PersistenceRequired:1b,IsImmuneToZombification:1b,Tags:["wild"]}"#,
        r#"summon hoglin 15.5 -59 17.5 {UUID:[I;9,9,114,2],Age:-24000,PersistenceRequired:1b,IsImmuneToZombification:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-007200000001 Pos",
        "data get entity 00000009-0000-0009-0000-007200000002 Pos",
        "execute as 00000009-0000-0009-0000-007200000001 on vehicle if entity @s[type=hoglin]",
    ],
    script: |session| play_acts_killing(session, &RIDE, RIDE_ACTS, RIDE_KILL),
};

pub const POPPY: Wild = Wild {
    group: POPPY_GROUP,
    scene: &[
        "gamemode creative",
        "time set noon",
        "gamerule advance_time false",
        "fill 9 -60 9 17 -58 17 minecraft:glass hollow",
        "fill 10 -58 10 16 -58 16 minecraft:air",
        "tick rate 100",
    ],
    masked: None,
    mobs: &[
        r#"summon villager 10.5 -59 10.5 {UUID:[I;9,9,115,1],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon iron_golem 14.5 -59 14.5 {UUID:[I;9,9,115,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-007300000002 Pos"],
    script: |session| play_acts_killing(session, &POPPY, POPPY_ACTS, POPPY_KILL),
};

const POPPY_TICKS: u64 = 2_000;
const POPPY_GIFT_TICKS: u64 = 150;
const POPPY_KILL: &[&str] = &["tick rate 20", "kill @e[tag=wild]", "fill 9 -60 9 17 -58 17 minecraft:air"];
const POPPY_ACTS: &[Act] = &[
    Act::Step(POPPY_TICKS),
    Act::Run(POPPY.looks),
    Act::Step(POPPY_TICKS),
    Act::Run(POPPY.looks),
    Act::Step(POPPY_TICKS),
    Act::Run(POPPY.looks),
    Act::Step(POPPY_GIFT_TICKS),
    Act::Run(POPPY.looks),
];

pub const GHASTLING: Wild = Wild {
    group: GHASTLING_GROUP,
    scene: &["gamemode creative", "time set noon"],
    masked: None,
    mobs: &[
        r#"summon happy_ghast 16.5 -57 12.5 {UUID:[I;9,9,116,1],Age:-24000,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon happy_ghast 4.5 -60 22.5 {UUID:[I;9,9,116,2],NoAI:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-007400000001 Pos", "data get entity 00000009-0000-0009-0000-007400000001 Health"],
    script: |session| play_acts(session, &GHASTLING, GHASTLING_ACTS),
};

const GHASTLING_TICKS: u64 = 200;
const GHASTLING_HURT: &[&str] = &["damage 00000009-0000-0009-0000-007400000001 1 minecraft:generic"];
const GHASTLING_ACTS: &[Act] = &[
    Act::Step(GHASTLING_TICKS),
    Act::Run(GHASTLING.looks),
    Act::Step(GHASTLING_TICKS),
    Act::Run(GHASTLING.looks),
    Act::Run(GHASTLING_HURT),
    Act::Step(GHASTLING_TICKS),
    Act::Run(GHASTLING.looks),
    Act::Step(GHASTLING_TICKS),
    Act::Run(GHASTLING.looks),
];

pub const TRAP: Wild = Wild {
    group: TRAP_GROUP,
    scene: &["gamemode creative", "time set midnight", "difficulty normal"],
    masked: None,
    mobs: &[r#"summon skeleton_horse 14.5 -60 12.5 {UUID:[I;9,9,117,1],SkeletonTrap:1b,Tags:["wild"]}"#],
    looks: &[
        "execute if entity @e[type=skeleton]",
        "execute if entity @e[type=skeleton_horse]",
    ],
    script: |session| play_acts_killing(session, &TRAP, TRAP_ACTS, TRAP_KILL),
};

pub const BRED: Wild = Wild {
    group: BRED_GROUP,
    scene: &["fill 10 -60 10 16 -58 16 minecraft:glass hollow", "fill 11 -58 11 15 -58 15 minecraft:air"],
    masked: None,
    mobs: &[
        r#"summon cow 11.5 -59 11.5 {UUID:[I;9,9,118,1],PersistenceRequired:1b,InLove:600,LoveCause:[I;-982590778,288635462,-1486187044,-1744291595],Tags:["wild"]}"#,
        r#"summon cow 15.5 -59 15.5 {UUID:[I;9,9,118,2],PersistenceRequired:1b,InLove:600,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[type=cow]",
        "execute if entity @a[advancements={minecraft:husbandry/breed_an_animal=true}]",
        "scoreboard players get Operator bred",
    ],
    script: |session| play_acts_killing(session, &BRED, BRED_ACTS, BRED_KILL),
};

pub const GOSSIP: Wild = Wild {
    group: GOSSIP_GROUP,
    scene: &["time set noon", "fill 10 -60 10 16 -58 16 minecraft:glass hollow", "fill 11 -58 11 15 -58 15 minecraft:air", "tick rate 200"],
    masked: None,
    mobs: &[],
    looks: &[
        "execute if entity @e[type=iron_golem]",
        "data get entity @e[type=iron_golem,limit=1] Pos",
        "data get entity 00000009-0000-0009-0000-007700000001 Pos",
    ],
    script: |session| play_acts_killing(session, &GOSSIP, GOSSIP_ACTS, GOSSIP_KILL),
};

pub const MORNING: Wild = Wild {
    group: MORNING_GROUP,
    scene: &[
        "time set 18000",
        "gamerule players_sleeping_percentage 101",
        "setblock 10 -60 8 red_bed[facing=east,part=foot]",
        "setblock 11 -60 8 red_bed[facing=east,part=head]",
    ],
    masked: None,
    mobs: &[r#"summon cat 14.5 -60 12.5 {UUID:[I;9,9,120,1],PersistenceRequired:1b,Owner:[I;-982590778,288635462,-1486187044,-1744291595],Tags:["wild"]}"#],
    looks: &[
        "data get entity 00000009-0000-0009-0000-007800000001 Pos",
        "execute if entity @e[type=item]",
        "data get entity @e[type=item,limit=1] Item",
    ],
    script: |session| play_acts_killing(session, &MORNING, MORNING_ACTS, MORNING_KILL),
};

pub const PIERCE: Wild = Wild {
    group: PIERCE_GROUP,
    scene: &[
        "tp @s 8.5 -60 8.5 0 0",
        r#"item replace entity @s weapon.mainhand with crossbow[charged_projectiles=[{id:"minecraft:arrow"}],enchantments={"minecraft:piercing":4}]"#,
    ],
    masked: None,
    mobs: &[
        r#"summon zombie 8.5 -60 12.0 {UUID:[I;9,9,121,1],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon skeleton 8.5 -60 12.65 {UUID:[I;9,9,121,2],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon villager 8.5 -60 13.3 {UUID:[I;9,9,121,3],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon pillager 8.5 -60 13.95 {UUID:[I;9,9,121,4],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon witch 8.5 -60 14.6 {UUID:[I;9,9,121,5],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[tag=wild]",
        "execute if entity @a[advancements={minecraft:adventure/arbalistic=true}]",
        "data get entity @s SelectedItem",
    ],
    script: |session| play_acts(session, &PIERCE, PIERCE_ACTS),
};

const PIERCE_ACTS: &[Act] = &[
    Act::UseHeld([0.0, 0.0]),
    Act::Step(PIERCE_TICKS),
    Act::Run(PIERCE.looks),
    Act::Run(&["kill @e[type=#minecraft:arrows]", "advancement revoke @a everything", "item replace entity @s weapon.mainhand with air"]),
];
const PIERCE_TICKS: u64 = 40;

pub const STAND: Wild = Wild {
    group: STAND_GROUP,
    scene: &[
        "tp @s 8.5 -60 8.5 0 0",
        r#"item replace entity @s weapon.mainhand with crossbow[charged_projectiles=[{id:"minecraft:arrow"}],enchantments={"minecraft:piercing":1}]"#,
    ],
    masked: None,
    mobs: &[
        r#"summon armor_stand 8.5 -60 12.0 {UUID:[I;9,9,122,1],Tags:["wild"]}"#,
        r#"summon zombie 8.5 -60 21.0 {UUID:[I;9,9,122,2],NoAI:1b,Health:1f,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[tag=wild]",
        "execute if entity @a[advancements={stand:both=true}]",
        "execute if entity @a[advancements={stand:two_kinds=true}]",
    ],
    script: |session| play_acts(session, &STAND, STAND_ACTS),
};

pub const EGG: Wild = Wild {
    group: EGG_GROUP,
    scene: &["gamemode survival", "tp @s 8.5 -60 8.5 0 0", "setblock 8 -60 10 dragon_egg"],
    masked: None,
    mobs: &[],
    looks: &["execute if block 8 -60 10 dragon_egg"],
    script: |session| play_acts(session, &EGG, EGG_ACTS),
};

const EGG_ACTS: &[Act] = &[
    Act::Punch([8, -60, 10]),
    Act::Step(EGG_TICKS),
    Act::Run(EGG.looks),
    Act::Run(&["kill @e[type=falling_block]", "fill -7 -61 -5 23 -50 25 air replace dragon_egg", "gamemode creative"]),
];
const EGG_TICKS: u64 = 40;

pub const EMBERS: Wild = Wild {
    group: EMBERS_GROUP,
    scene: &[],
    masked: None,
    mobs: &[
        r#"summon item 8.5 -60 12.5 {UUID:[I;9,9,123,1],Fire:200s,PickupDelay:32767s,Item:{id:"minecraft:netherite_ingot",count:1},Tags:["wild"]}"#,
        r#"summon item 10.5 -60 12.5 {UUID:[I;9,9,123,2],Fire:200s,PickupDelay:32767s,Item:{id:"minecraft:iron_ingot",count:1},Tags:["wild"]}"#,
        r##"summon item 12.5 -60 12.5 {UUID:[I;9,9,123,3],PickupDelay:32767s,Item:{id:"minecraft:stick",count:1,components:{"minecraft:damage_resistant":{types:"#minecraft:ignites_armor_stands"}}},Tags:["wild"]}"##,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-007b00000001 Fire",
        "data get entity 00000009-0000-0009-0000-007b00000002 Fire",
        "execute if entity 00000009-0000-0009-0000-007b00000003",
    ],
    script: |session| play_acts(session, &EMBERS, EMBERS_ACTS),
};

const EMBERS_ACTS: &[Act] = &[
    Act::Step(EMBERS_TICKS),
    Act::Run(EMBERS.looks),
    Act::Run(&["damage 00000009-0000-0009-0000-007b00000003 10 minecraft:lava", "damage 00000009-0000-0009-0000-007b00000003 10 minecraft:in_fire"]),
    Act::Step(EMBERS_TICKS),
    Act::Run(EMBERS.looks),
];
const EMBERS_TICKS: u64 = 3;

pub const CHANCE: Wild = Wild {
    group: CHANCE_GROUP,
    scene: &["setblock 8 -60 10 dirt", "setblock 10 -60 10 dirt", "setblock 12 -60 10 dirt", "time set 1000", "scoreboard objectives add chance dummy", "scoreboard players set @s chance 1"],
    masked: None,
    mobs: &[],
    looks: &["execute if entity @s[advancements={chance:ticking=true}]"],
    script: |session| play_acts(session, &CHANCE, CHANCE_ACTS),
};

const CHANCE_ACTS: &[Act] = &[
    Act::Step(CHANCE_TICKS),
    Act::Run(&["setblock 8 -60 10 air destroy"]),
    Act::Step(CHANCE_TICKS),
    Act::Run(&["setblock 10 -60 10 air destroy"]),
    Act::Step(CHANCE_TICKS),
    Act::Run(&["setblock 12 -60 10 air destroy"]),
    Act::Run(CHANCE.looks),
    Act::Run(&["scoreboard players reset @s chance", "kill @e[type=item]", "advancement revoke @a everything"]),
];
const CHANCE_TICKS: u64 = 20;

const STAND_ACTS: &[Act] = &[
    Act::UseHeld([0.0, 0.0]),
    Act::Step(PIERCE_TICKS),
    Act::Run(STAND.looks),
    Act::Run(&["kill @e[type=#minecraft:arrows]", "kill @e[type=item]", "advancement revoke @a everything", "item replace entity @s weapon.mainhand with air"]),
];

const MORNING_TICKS: u64 = 100;
const MORNING_BED: [i32; 3] = [10, -60, 8];
const MORNING_KILL: &[&str] = &[
    "gamerule players_sleeping_percentage 100",
    "time set noon",
    "kill @e[type=cat]",
    "fill 10 -60 8 11 -60 8 minecraft:air",
    "kill @e[type=item]",
    "tp @s 8.5 -60 8.5 0 0",
];
const MORNING_ACTS: &[Act] = &[
    Act::Run(&["tp @s 10.9 -59.4375 8.5 -90 0"]),
    Act::UseTop(MORNING_BED),
    Act::Step(MORNING_TICKS),
    Act::Run(MORNING.looks),
    Act::Step(MORNING_TICKS),
    Act::Run(MORNING.looks),
    Act::Run(&["schedule function morning:wake 20t"]),
    Act::Step(MORNING_TICKS),
    Act::Run(MORNING.looks),
];

const GOSSIP_TICKS: u64 = 200;
const GOSSIP_KILL: &[&str] = &["tick rate 20", "kill @e[type=villager]", "kill @e[type=iron_golem]", "fill 10 -60 10 16 -58 16 minecraft:air"];
const GOSSIP_ACTS: &[Act] = &[
    Act::Step(GOSSIP_TIME),
    Act::Run(&["tick rate 20"]),
    Act::InPhase(r#"summon villager 11.5 -59 11.5 {UUID:[I;9,9,119,1],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::InPhase(r#"summon villager 13.5 -59 11.5 {UUID:[I;9,9,119,2],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::InPhase(r#"summon villager 15.5 -59 11.5 {UUID:[I;9,9,119,3],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::InPhase(r#"summon villager 11.5 -59 15.5 {UUID:[I;9,9,119,4],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::InPhase(r#"summon villager 13.5 -59 15.5 {UUID:[I;9,9,119,5],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::InPhase(r#"summon villager 15.5 -59 15.5 {UUID:[I;9,9,119,6],PersistenceRequired:1b,Brain:{memories:{"minecraft:last_slept":{value:9000000000000000000L}}},Tags:["wild"]}"#),
    Act::Step(GOSSIP_TICKS),
    Act::Run(GOSSIP.looks),
    Act::Step(GOSSIP_TICKS),
    Act::Run(GOSSIP.looks),
    Act::Step(GOSSIP_TICKS),
    Act::Run(GOSSIP.looks),
    Act::Step(GOSSIP_TICKS),
    Act::Run(GOSSIP.looks),
];
const GOSSIP_TIME: u64 = 1200;

const BRED_TICKS: u64 = 150;
const BRED_KILL: &[&str] = &[
    "kill @e[type=cow]",
    "kill @e[type=experience_orb]",
    "scoreboard objectives remove bred",
    "advancement revoke @a everything",
    "fill 10 -60 10 16 -58 16 minecraft:air",
];
const BRED_ACTS: &[Act] = &[
    Act::Run(&["scoreboard objectives add bred minecraft.custom:minecraft.animals_bred"]),
    Act::Step(BRED_TICKS),
    Act::Run(BRED.looks),
    Act::Step(BRED_TICKS),
    Act::Run(BRED.looks),
    Act::Step(BRED_TICKS),
    Act::Run(BRED.looks),
];

const TRAP_TICKS: u64 = 120;
const TRAP_KILL: &[&str] = &["kill @e[type=skeleton]", "kill @e[type=skeleton_horse]", "kill @e[type=item]"];
const TRAP_ACTS: &[Act] = &[
    Act::Step(TRAP_TICKS),
    Act::Run(TRAP.looks),
    Act::Step(TRAP_TICKS),
    Act::Run(TRAP.looks),
    Act::Step(TRAP_TICKS),
    Act::Run(TRAP.looks),
];

const RIDE_TICKS: u64 = 150;
const RIDE_KILL: &[&str] = &["kill @e[tag=wild]", "fill 10 -60 12 16 -58 18 minecraft:air"];
const RIDE_ACTS: &[Act] = &[
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
    Act::Step(RIDE_TICKS),
    Act::Run(RIDE.looks),
];

const CRACK_TICKS: u64 = 60;
const CRACK_KILL: &[&str] = &["kill @e[tag=wild]", "fill 10 -60 12 24 -60 12 minecraft:air"];
const CRACK_ACTS: &[Act] = &[Act::Step(CRACK_TICKS), Act::Run(CRACK.looks)];

const STOMP_TICKS: u64 = 200;
const STOMP_KILL: &[&str] = &["kill @e[tag=wild]", "fill 9 -61 9 21 -56 21 minecraft:air", "fill 9 -61 9 21 -61 21 minecraft:grass_block"];
const STOMP_ACTS: &[Act] = &[
    Act::Step(STOMP_TICKS),
    Act::Run(STOMP.looks),
    Act::Step(STOMP_TICKS),
    Act::Run(STOMP.looks),
    Act::Step(STOMP_TICKS),
    Act::Run(STOMP.looks),
];

const WARNING_TICKS: u64 = 240;
const SUMMON_KILL: &[&str] = &["kill @e[type=warden]", "setblock 16 -60 8 minecraft:air", "setblock 18 -60 8 minecraft:air"];
const SUMMON_ACTS: &[Act] = &[
    Act::InPhase(r#"summon snowball 18.5 -57.5 8.5 {UUID:[I;9,9,111,1],Owner:[I;-982590778,288635462,-1486187044,-1744291595],Motion:[0.0d,-0.5d,0.0d]}"#),
    Act::Step(WARNING_TICKS),
    Act::Run(SUMMON.looks),
    Act::InPhase(r#"summon snowball 18.5 -57.5 8.5 {UUID:[I;9,9,111,2],Owner:[I;-982590778,288635462,-1486187044,-1744291595],Motion:[0.0d,-0.5d,0.0d]}"#),
    Act::Step(WARNING_TICKS),
    Act::InPhase(r#"summon snowball 18.5 -57.5 8.5 {UUID:[I;9,9,111,3],Owner:[I;-982590778,288635462,-1486187044,-1744291595],Motion:[0.0d,-0.5d,0.0d]}"#),
    Act::Step(WARNING_TICKS),
    Act::Run(SUMMON.looks),
    Act::InPhase(r#"summon snowball 18.5 -57.5 8.5 {UUID:[I;9,9,111,4],Owner:[I;-982590778,288635462,-1486187044,-1744291595],Motion:[0.0d,-0.5d,0.0d]}"#),
    Act::Step(WARNING_TICKS),
    Act::Run(SUMMON.looks),
    Act::Step(WARNING_TICKS),
    Act::Run(SUMMON.looks),
];

pub const PROTECTOR_FAR: FarSpawning = FarSpawning { wild: &PROTECTOR, ..SIEGE_FAR };

const PROTECTOR_TICKS: u64 = 120;
const PROTECTOR_KILL: &[&str] = &["gamerule spawn_mobs false", "kill @e[type=!player]", "setblock 20 -59 20 minecraft:air", "setblock 20 -60 20 minecraft:air", "setblock 20 -58 20 minecraft:air"];
const PROTECTOR_SETTLE: &[&str] = &["kill @e[type=item]", "fill -48 -64 -48 63 -64 63 minecraft:stone replace minecraft:bedrock", "save-all flush"];
const PROTECTOR_ACTS: &[Act] = &[
    Act::Step(PROTECTOR_TICKS),
    Act::Run(PROTECTOR.looks),
    Act::Step(PROTECTOR_TICKS),
    Act::Run(PROTECTOR.looks),
];
const TRADER_ACTS: &[Act] = &[
    TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT, TRADER_WAIT,
    Act::Step(BEFORE_TRADER_TICKS),
    Act::Run(TRADER.looks),
    Act::Run(NORMAL_RATE),
    Act::Step(TRADER_ARRIVAL_TICKS),
    Act::Run(TRADER.looks),
    Act::Step(TRADER_WALK_TICKS),
    Act::Run(TRADER.looks),
];

const DUSK_BEFORE_SIEGE: &[&str] = &["time set 17995"];
const SIEGE_NIGHT_TICKS: u64 = 10;
const SIEGE_TICKS: u64 = 80;
const SIEGE_KILL: &[&str] = &["gamerule spawn_mobs false", "gamerule advance_time false", "kill @e[type=!player]", "function siege:clear"];
const SIEGE_NIGHT: [Act; 2] = [Act::Run(DUSK_BEFORE_SIEGE), Act::Step(SIEGE_NIGHT_TICKS)];
const SIEGE_ACTS: &[Act] = &[
    Act::Step(SIEGE_TICKS),
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1], SIEGE_NIGHT[0], SIEGE_NIGHT[1],
    Act::Step(SIEGE_TICKS),
    Act::Run(SIEGE.looks),
];

pub const NAP: Wild = Wild {
    group: NAP_GROUP,
    scene: &["time set 1000", "gamemode creative", "fill 16 -57 16 26 -57 26 minecraft:stone"],
    masked: None,
    mobs: &[
        r#"summon fox 21.5 -60 21.5 {UUID:[I;9,9,86,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon fox 4.5 -60 20.5 {UUID:[I;9,9,86,2],PersistenceRequired:1b,Type:"snow",Tags:["wild"]}"#,
        r#"summon fox 2.5 -60 4.5 {UUID:[I;9,9,86,3],NoAI:1b,PersistenceRequired:1b,Crouching:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005600000001 Sleeping",
        "data get entity 00000009-0000-0009-0000-005600000001 Pos",
        "data get entity 00000009-0000-0009-0000-005600000002 Sleeping",
        "data get entity 00000009-0000-0009-0000-005600000002 Pos",
        r#"execute as 00000009-0000-0009-0000-005600000003 if predicate {type:"minecraft:entity_properties",entity:"this",predicate:{flags:{is_crouching:true}}}"#,
    ],
    script: play_nap,
};

const NAP_TICKS: u64 = 200;

fn play_nap(session: &mut Session) {
    play_steps(session, &NAP, &[NAP_TICKS, NAP_TICKS], LAST_TICKS);
}

pub const BARTER: Wild = Wild {
    group: BARTER_GROUP,
    scene: &["time set 1000", "gamemode creative", "item replace entity @s armor.head with minecraft:golden_helmet"],
    masked: None,
    mobs: &[
        r#"summon piglin 8.5 -60 16.5 {UUID:[I;9,9,81,1],PersistenceRequired:1b,IsImmuneToZombification:1b,Tags:["wild"]}"#,
        r#"summon item 8.5 -60 14.5 {UUID:[I;9,9,81,2],PickupDelay:0s,Item:{id:"minecraft:gold_ingot",count:2},Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005100000001 Pos",
        "data get entity 00000009-0000-0009-0000-005100000001 equipment",
        r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    ],
    script: play_barter,
};

const BARTER_TICKS: u64 = 300;

fn play_barter(session: &mut Session) {
    play_steps(session, &BARTER, &[BARTER_TICKS], BARTER_TICKS);
}

pub const BEG: Wild = Wild {
    group: BEG_GROUP,
    scene: &["time set 1000", "gamemode creative", "item replace entity @s weapon.mainhand with minecraft:bone"],
    masked: Some(WOLF_DATA_ANGER_END_TIME),
    mobs: &[
        r#"summon wolf 8.5 -60 14.5 {UUID:[I;9,9,82,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon wolf 10.5 -60 16.5 {UUID:[I;9,9,82,2],PersistenceRequired:1b,variant:"minecraft:ashen",Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005200000001 Pos",
        "data get entity 00000009-0000-0009-0000-005200000002 Pos",
    ],
    script: |session| play(session, &BEG),
};

pub const TONGUE: Wild = Wild {
    group: TONGUE_GROUP,
    scene: &["time set 1000", "gamemode creative", "difficulty easy"],
    masked: None,
    mobs: &[
        r#"summon frog 8.5 -60 16.5 {UUID:[I;9,9,83,1],PersistenceRequired:1b,variant:"minecraft:warm",Tags:["wild"]}"#,
        r#"summon slime 10.5 -60 18.5 {UUID:[I;9,9,83,2],Size:0,NoAI:1b,Tags:["wild"]}"#,
        r#"summon magma_cube 6.5 -60 18.5 {UUID:[I;9,9,83,3],Size:0,NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "data get entity 00000009-0000-0009-0000-005300000001 Pos",
        r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
        "execute if entity @e[type=slime]",
        "execute if entity @e[type=magma_cube]",
    ],
    script: |session| play(session, &TONGUE),
};

fn play_eggs(session: &mut Session) {
    play_steps(session, &EGGS, &[FIRST_TICKS], LAST_TICKS);
}

pub const BELL: Wild = Wild {
    group: BELL_GROUP,
    scene: &[
        "time set 1000",
        "gamemode creative",
        "setblock 12 -60 12 minecraft:red_bed[part=foot,facing=east]",
        "setblock 13 -60 12 minecraft:red_bed[part=head,facing=east]",
        "setblock 4 -60 4 minecraft:bell[attachment=floor,facing=north]",
    ],
    masked: None,
    mobs: &[
        r#"summon villager 6.5 -60 14.5 {UUID:[I;9,9,60,1],Tags:["wild"]}"#,
        r#"summon villager 16.5 -60 6.5 {UUID:[I;9,9,60,2],Tags:["wild"]}"#,
    ],
    looks: &[
        r#"data get entity 00000009-0000-0009-0000-003c00000001 Brain.memories."minecraft:meeting_point""#,
        r#"data get entity 00000009-0000-0009-0000-003c00000001 Brain.memories."minecraft:home""#,
        r#"data get entity 00000009-0000-0009-0000-003c00000001 Brain.memories."minecraft:heard_bell_time""#,
        r#"data get entity 00000009-0000-0009-0000-003c00000002 Brain.memories."minecraft:meeting_point""#,
        r#"data get entity 00000009-0000-0009-0000-003c00000002 Brain.memories."minecraft:home""#,
        r#"data get entity 00000009-0000-0009-0000-003c00000002 Brain.memories."minecraft:heard_bell_time""#,
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=villager]"}"#,
    ],
    script: play_bell,
};

const RING: &[&str] = &["setblock 3 -60 4 minecraft:redstone_block"];
const RING_TICKS: u64 = 100;
const HIDE_TICKS: u64 = 300;

fn play_bell(session: &mut Session) {
    use Act::{Run, Step};
    let looks = Run(BELL.looks);
    play_acts(session, &BELL, &[Step(FIRST_TICKS), looks, Run(RING), Step(RING_TICKS), looks, Step(HIDE_TICKS), looks]);
}

pub const FROST: Wild = Wild {
    group: FROST_GROUP,
    scene: &[
        "gamemode creative",
        "time set 18000",
        "fill 7 -61 19 9 -57 21 minecraft:glass hollow",
        "fill 8 -60 20 8 -58 20 minecraft:powder_snow",
    ],
    masked: None,
    mobs: &[r#"summon skeleton 8.5 -60 20.5 {UUID:[I;9,9,51,1],PersistenceRequired:1b,FreezingTime:100,Tags:["wild"]}"#],
    looks: &["data get entity @e[tag=wild,limit=1] StrayConversionTime"],
    script: play_frost,
};

const FROST_TICKS: u64 = 300;

pub const BOARS: Wild = Wild {
    group: BOARS_GROUP,
    scene: &["difficulty normal", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon hoglin 8.5 -60 15.5 {UUID:[I;9,9,57,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon hoglin 12.5 -60 18.5 {UUID:[I;9,9,57,2],Age:-24000,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity @s Pos"],
    script: play_boars,
};

const BOAR_TICKS: u64 = 160;

fn play_boars(session: &mut Session) {
    play_steps(session, &BOARS, &[BOAR_TICKS, BOAR_TICKS], LAST_TICKS);
}

pub const GOO: Wild = Wild {
    group: GOO_GROUP,
    scene: &["difficulty normal", "time set 18000", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon slime 8.5 -60 13.5 {UUID:[I;9,9,56,1],Size:2,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon magma_cube 12.5 -60 14.5 {UUID:[I;9,9,56,2],Size:1,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon sulfur_cube 4.5 -60 14.5 {UUID:[I;9,9,56,3],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon item 6.5 -60 16.5 {UUID:[I;9,9,56,4],Item:{id:"minecraft:slime_ball",count:2},Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003800000003 Pos"],
    script: |session| play_ending(session, &GOO, SETUP, &[KILL, KILL_SPLITS], THAWED),
};

pub const CHARGE: Wild = Wild {
    group: CHARGE_GROUP,
    scene: &["difficulty normal", "effect give @s resistance infinite 3 true", "fill 2 -62 4 16 -60 26 water"],
    masked: None,
    mobs: &[
        r#"summon zombie_nautilus 12.5 -62 18.5 {UUID:[I;9,9,55,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon nautilus 4.5 -62 16.5 {UUID:[I;9,9,55,2],PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003700000001 Pos"],
    script: |session| play_ending(session, &CHARGE, SETUP, &[KILL], FROZEN),
};

pub const BERRIES: Wild = Wild {
    group: BERRIES_GROUP,
    scene: &[
        "gamemode creative",
        "time set 1000",
        "setblock 12 -60 16 minecraft:sweet_berry_bush[age=3]",
        "setblock 13 -60 16 minecraft:sweet_berry_bush[age=3]",
        "setblock 4 -60 20 minecraft:sweet_berry_bush[age=2]",
    ],
    masked: None,
    mobs: &[
        r#"summon fox 10.5 -60 18.5 {UUID:[I;9,9,54,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon fox 6.5 -60 20.5 {UUID:[I;9,9,54,2],Type:"snow",PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-003600000001 Sleeping", "data get entity 00000009-0000-0009-0000-003600000002 equipment"],
    script: |session| play(session, &BERRIES),
};

pub const CUBS: Wild = Wild {
    group: CUBS_GROUP,
    scene: &["difficulty normal", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon polar_bear 8.5 -60 11.5 {UUID:[I;9,9,53,1],Age:-24000,PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon polar_bear 8.5 -60 17.5 {UUID:[I;9,9,53,2],PersistenceRequired:1b,Rotation:[180f,0f],Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "data get entity 00000009-0000-0009-0000-003500000002 Pos"],
    script: |session| play(session, &CUBS),
};

pub const STATUES: Wild = Wild {
    group: STATUES_GROUP,
    scene: &["gamemode creative"],
    masked: None,
    mobs: &[
        r#"summon copper_golem 4.5 -60 16.5 {UUID:[I;9,9,52,1],weather_state:"oxidized",next_weather_age:0L,Tags:["wild"]}"#,
        r#"summon copper_golem 12.5 -60 16.5 {UUID:[I;9,9,52,2],weather_state:"oxidized",next_weather_age:0L,Tags:["wild"]}"#,
        r#"summon copper_golem 8.5 -60 22.5 {UUID:[I;9,9,52,3],weather_state:"weathered",next_weather_age:1L,Tags:["wild"]}"#,
    ],
    looks: &["data get entity 00000009-0000-0009-0000-003400000003 weather_state"],
    script: |session| play(session, &STATUES),
};

fn play_frost(session: &mut Session) {
    play_steps(session, &FROST, &[FIRST_TICKS, FROST_TICKS], FROST_TICKS);
}

pub const SWARM: Wild = Wild {
    group: SWARM_GROUP,
    scene: &["difficulty normal", "effect give @s resistance infinite 3 true"],
    masked: None,
    mobs: &[
        r#"summon zombified_piglin 8.5 -60 16.5 {UUID:[I;9,9,50,1],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon zombified_piglin 12.5 -60 20.5 {UUID:[I;9,9,50,2],PersistenceRequired:1b,Tags:["wild"]}"#,
        r#"summon zombified_piglin 4.5 -60 22.5 {UUID:[I;9,9,50,3],PersistenceRequired:1b,IsBaby:1b,Tags:["wild"]}"#,
    ],
    looks: &["data get entity @s Health", "damage 00000009-0000-0009-0000-003200000001 1 minecraft:player_attack by @s"],
    script: |session| play(session, &SWARM),
};

fn play_daylight(session: &mut Session) {
    play_steps(session, &DAYLIGHT, &[DAYLIGHT_TICKS, DAYLIGHT_TICKS], LAST_TICKS);
}

fn play_steps(session: &mut Session, wild: &Wild, first: &[u64], last: u64) {
    let mut acts: Vec<Act> = first.iter().map(|&ticks| Act::Step(ticks)).collect();
    acts.extend([Act::Run(wild.looks), Act::Step(last), Act::Run(wild.looks)]);
    play_acts(session, wild, &acts);
}

#[derive(Clone, Copy)]
enum Act {
    Run(&'static [&'static str]),
    UseTop([i32; 3]),
    Punch([i32; 3]),
    UseHeld([f32; 2]),
    InPhase(&'static str),
    Step(u64),
}

fn summon(session: &mut Session, mobs: &[&str]) -> u64 {
    let first = session.transcript.time_syncs + 1;
    mobs.iter().map(|mob| synced_command(session, mob, SETTLE)).min().unwrap_or(first)
}

fn play_acts(session: &mut Session, wild: &Wild, acts: &[Act]) {
    play_acts_killing(session, wild, acts, KILL);
}

fn play_acts_killing(session: &mut Session, wild: &Wild, acts: &[Act], kill: &[&str]) {
    play_acts_ending(session, wild, acts, kill, THAWED);
}

fn play_acts_ending(session: &mut Session, wild: &Wild, acts: &[Act], kill: &[&str], ending: &[&[&str]]) {
    session.transcript.confirm_teleports = true;
    session.transcript.hide_combat_end = true;
    session.transcript.masked_data = wild.masked;
    run(session, SETUP);
    run(session, wild.scene);
    let summoned = summon(session, wild.mobs);
    for act in acts {
        match *act {
            Act::Run(commands) => run(session, commands),
            Act::UseHeld(rotation) => {
                let sync = stepping::in_forced_send_phase(session, summoned);
                stepping::step_at_sync(session, sync, &format!("uses the held item at {rotation:?}"), &[Sequence::default().use_item(MAIN_HAND, rotation)], SETTLE);
            }
            Act::UseTop(block) => session.step(&format!("uses the top of {block:?}"), &[Sequence::default().click(MAIN_HAND, block, Direction::Up, BLOCK_TOP)], SETTLE),
            Act::Punch(block) => {
                let hand = Sequence::default();
                session.step(&format!("punches {block:?}"), &[hand.start(block), hand.abort(block)], SETTLE);
            }
            Act::InPhase(command) => command_in_phase(session, summoned, command, SETTLE),
            Act::Step(ticks) => step_ticks_in_phase(session, summoned, ticks),
        }
    }
    kill_in_phase(session, summoned, kill);
    for commands in ending {
        run(session, commands);
    }
}

fn play_roar(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.hide_combat_end = true;
    run(session, SETUP);
    run(session, ROAR.scene);
    session.step("raises the shield toward the ravager", &[Sequence::starting_at(1).use_item(OFF_HAND, SOUTH)], SETTLE);
    let summoned = summon(session, ROAR.mobs);
    step_ticks_in_phase(session, summoned, FIRST_TICKS);
    run(session, ROAR.looks);
    step_ticks_in_phase(session, summoned, LAST_TICKS);
    run(session, ROAR.looks);
    kill_in_phase(session, summoned, KILL);
    for commands in THAWED {
        run(session, commands);
    }
}

const RAID_SCENE: &[&str] = &[
    "time set 1000",
    "gamemode creative",
    "difficulty normal",
    "setblock 12 -60 12 minecraft:red_bed[part=foot,facing=east]",
    "setblock 13 -60 12 minecraft:red_bed[part=head,facing=east]",
];
const BAD_OMEN: &[&str] = &["effect give @s minecraft:raid_omen 100 0", "effect give @s minecraft:bad_omen 30 0"];
const RAID_OMEN: &[&str] = &["data get entity @s raid_omen_position", "effect clear @s minecraft:raid_omen", "effect give @s minecraft:raid_omen 1 0"];
const RAID_LOOKS: &[&str] = &["execute if entity @e[type=pillager]", "execute if entity @e[type=vindicator]", "data get entity 00000009-0000-0009-0000-002900000001 Health"];
const RAID_END: &[&str] = &["gamerule raids false", "kill @e[type=!player]"];
const OMEN_TURNS: Duration = Duration::from_millis(1500);
const OMEN_RUNS_OUT: Duration = Duration::from_millis(2500);
const PRE_RAID_TICKS: u64 = 300;
const WAVE_TICKS: u64 = 200;

pub const RAID: Wild = Wild {
    group: RAID_GROUP,
    scene: RAID_SCENE,
    masked: None,
    mobs: &[r#"summon villager 14.5 -60 14.5 {UUID:[I;9,9,41,1],Tags:["wild"]}"#],
    looks: &[r#"execute if entity @e[type=villager,nbt={Brain:{memories:{"minecraft:home":{}}}}]"#],
    script: play_raid,
};

fn play_raid(session: &mut Session) {
    play_raid_with(session, &RAID, &RaidPlay { before_wave: &[], after_wave: &[], looks: RAID_LOOKS });
}

pub const VICTORY: Wild = Wild {
    group: VICTORY_GROUP,
    scene: VICTORY_SCENE,
    masked: None,
    mobs: &[
        r#"summon villager 14.5 -60 14.5 {UUID:[I;9,9,61,1],Tags:["wild"]}"#,
        r#"summon villager 10.5 -60 16.5 {UUID:[I;9,9,61,2],Tags:["wild"]}"#,
    ],
    looks: &[r#"execute if entity @e[type=villager,nbt={Brain:{memories:{"minecraft:home":{}}}}]"#],
    script: play_victory,
};

const VICTORY_SCENE: &[&str] = &[
    "time set 1000",
    "gamemode creative",
    "difficulty easy",
    "setblock 12 -60 12 minecraft:red_bed[part=foot,facing=east]",
    "setblock 13 -60 12 minecraft:red_bed[part=head,facing=east]",
];
const KILL_RAIDERS: &[&str] = &["kill @e[type=!player,type=!villager]"];
const HERO_KILL: &[&str] = &["damage @e[type=#minecraft:raiders,limit=1,sort=nearest] 1000 minecraft:player_attack by @s", "kill @e[type=!player,type=!villager]"];
const NEXT_WAVE_TICKS: u64 = 320;
const VICTORY_TICKS: u64 = 60;
const CELEBRATION_TICKS: u64 = 300;
const VICTORY_LOOKS: &[&str] = &[
    "data get entity 00000009-0000-0009-0000-003d00000001 Pos",
    "data get entity 00000009-0000-0009-0000-003d00000002 Pos",
    "execute if entity @e[type=firework_rocket]",
    "effect clear @s minecraft:hero_of_the_village",
];

fn play_victory(session: &mut Session) {
    let waves = &[
        (KILL_RAIDERS, NEXT_WAVE_TICKS),
        (KILL_RAIDERS, NEXT_WAVE_TICKS),
        (HERO_KILL, VICTORY_TICKS),
        (VICTORY_LOOKS, CELEBRATION_TICKS),
    ];
    play_raid_with(session, &VICTORY, &RaidPlay { before_wave: &[], after_wave: waves, looks: VICTORY_LOOKS });
}

pub const HEALERS: Wild = Wild {
    group: HEALERS_GROUP,
    scene: HEALERS_SCENE,
    masked: None,
    mobs: &[
        r#"summon villager 14.5 -60 14.5 {UUID:[I;9,9,58,1],Tags:["wild"]}"#,
        r#"summon witch 4.5 -60 -97.5 {UUID:[I;9,9,58,2],CanJoinRaid:1b,PersistenceRequired:1b,Tags:["wild"]}"#,
    ],
    looks: &[r#"execute if entity @e[type=villager,nbt={Brain:{memories:{"minecraft:home":{}}}}]"#],
    script: play_healers,
};

const HEALERS_SCENE: &[&str] = &[
    "time set 1000",
    "gamemode creative",
    "difficulty normal",
    "setblock 12 -60 12 minecraft:red_bed[part=foot,facing=east]",
    "setblock 13 -60 12 minecraft:red_bed[part=head,facing=east]",
    "fill 3 -61 -99 5 -57 -96 minecraft:glass hollow",
];
const HEALERS_FREED: &[&str] = &["fill 3 -60 -99 5 -57 -96 minecraft:air", "data get entity 00000009-0000-0009-0000-003a00000002 Wave"];
const HEALING: &[&str] = &["execute as @e[type=pillager] run damage @s 6 minecraft:generic"];
const HEALER_LOOKS: &[&str] = &[
    "data get entity 00000009-0000-0009-0000-003a00000002 Wave",
    "execute if entity @e[type=pillager]",
    "data get entity 00000009-0000-0009-0000-002900000001 Health",
];
const HEAL_TICKS: u64 = 160;

struct RaidPlay<'a> {
    before_wave: &'static [&'static str],
    after_wave: &'a [(&'static [&'static str], u64)],
    looks: &'static [&'static str],
}

fn play_healers(session: &mut Session) {
    play_raid_with(session, &HEALERS, &RaidPlay { before_wave: HEALERS_FREED, after_wave: &[(HEALING, HEAL_TICKS)], looks: HEALER_LOOKS });
}

fn play_raid_with(session: &mut Session, wild: &Wild, play: &RaidPlay) {
    session.transcript.confirm_teleports = true;
    session.transcript.hide_combat_end = true;
    run(session, SETUP);
    run(session, wild.scene);
    let summoned = summon(session, wild.mobs);
    step_ticks_in_phase(session, summoned, FIRST_TICKS);
    run(session, wild.looks);
    run(session, BAD_OMEN);
    session.step("turns the bad omen into a raid omen", &[play::client_tick_end()], OMEN_TURNS);
    run(session, RAID_OMEN);
    session.step("lets the raid omen run out", &[play::client_tick_end()], OMEN_RUNS_OUT);
    step_ticks_in_phase(session, summoned, PRE_RAID_TICKS);
    run(session, play.before_wave);
    step_ticks_in_phase(session, summoned, WAVE_TICKS);
    for &(commands, ticks) in play.after_wave {
        run(session, commands);
        step_ticks_in_phase(session, summoned, ticks);
    }
    run(session, play.looks);
    run(session, RAID_END);
    step_ticks_in_phase(session, summoned, DEATH_TICKS);
    for commands in THAWED {
        run(session, commands);
    }
}

const SPAWN_SCENE: &[&str] = &["gamemode creative", "time set midnight", "gamerule spawn_mobs true", "difficulty normal"];
const SPAWN_STOP: &[&str] = &["gamerule spawn_mobs false", "kill @e[type=!player]"];
const KILL_SPLITS: &[&str] = &["kill @e[type=!player]"];
const SPAWN_KILLS: &[&[&str]] = &[SPAWN_STOP, KILL_SPLITS, KILL_SPLITS];

pub const SPAWNING: Wild = Wild {
    group: SPAWNING_GROUP,
    scene: SPAWN_SCENE,
    masked: None,
    mobs: &[
        r#"summon cow 0.5 -60 -24.5 {UUID:[I;9,9,30,1],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 2.5 -60 -24.5 {UUID:[I;9,9,30,2],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 -24.5 {UUID:[I;9,9,30,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 6.5 -60 -24.5 {UUID:[I;9,9,30,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 8.5 -60 -24.5 {UUID:[I;9,9,30,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 10.5 -60 -24.5 {UUID:[I;9,9,30,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 12.5 -60 -24.5 {UUID:[I;9,9,30,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 14.5 -60 -24.5 {UUID:[I;9,9,30,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 16.5 -60 -24.5 {UUID:[I;9,9,30,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 18.5 -60 -24.5 {UUID:[I;9,9,30,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[],
    script: |session| play_ending(session, &SPAWNING, SETUP, SPAWN_KILLS, FROZEN),
};

const LUSH_SPAWN_SCENE: &[&str] = &[
    "gamemode creative",
    "time set noon",
    "fillbiome -40 -64 -40 39 -60 39 minecraft:lush_caves",
    "fill -40 -62 -40 39 -62 39 minecraft:clay",
    "fill -40 -61 -40 39 -60 39 minecraft:water",
    "fill -2 -61 -26 21 -61 -24 minecraft:stone",
    "fill -2 -60 -26 21 -60 -24 minecraft:air",
    "gamerule spawn_mobs true",
    "difficulty normal",
];

pub const LUSH_SPAWNING: Wild = Wild {
    group: LUSH_SPAWNING_GROUP,
    scene: LUSH_SPAWN_SCENE,
    masked: None,
    mobs: &[
        r#"summon cow 0.5 -60 -24.5 {UUID:[I;9,9,90,1],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 2.5 -60 -24.5 {UUID:[I;9,9,90,2],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 4.5 -60 -24.5 {UUID:[I;9,9,90,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 6.5 -60 -24.5 {UUID:[I;9,9,90,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 8.5 -60 -24.5 {UUID:[I;9,9,90,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 10.5 -60 -24.5 {UUID:[I;9,9,90,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 12.5 -60 -24.5 {UUID:[I;9,9,90,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 14.5 -60 -24.5 {UUID:[I;9,9,90,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 16.5 -60 -24.5 {UUID:[I;9,9,90,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 18.5 -60 -24.5 {UUID:[I;9,9,90,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[
        "execute if entity @e[type=axolotl]",
        r#"tellraw @s {"nbt":"Variant","entity":"@e[type=axolotl]"}"#,
        r#"tellraw @s {"nbt":"Pos","entity":"@e[type=axolotl]"}"#,
        "execute if entity @e[type=tropical_fish]",
    ],
    script: |session| play_ending(session, &LUSH_SPAWNING, SETUP, SPAWN_KILLS, &[LUSH_SETTLE_SAVES]),
};

pub struct FarSpawning {
    pub wild: &'static Wild,
    entities: &'static str,
    forced: &'static [&'static str],
    dimension: &'static str,
    chunks: [[i32; 2]; 2],
}

const NETHER_SPAWN_SCENE: &[&str] = &[
    "gamemode creative",
    "gamerule spawn_mobs true",
    "difficulty normal",
    "execute in minecraft:the_nether run fill -1 70 -1 1 71 1 minecraft:air",
    "execute in minecraft:the_nether run setblock 0 69 0 minecraft:glass",
    "execute in minecraft:the_nether run fill -8 70 -8 10 71 -8 minecraft:air",
    "execute in minecraft:the_nether run fill -8 69 -8 10 69 -8 minecraft:glass",
    "advancement grant @s only minecraft:nether/explore_nether minecraft:nether_wastes",
    "execute in minecraft:the_nether run tp @s 0.5 70 0.5 0 0",
];

pub const NETHER_SPAWNING: Wild = Wild {
    group: NETHER_SPAWNING_GROUP,
    scene: NETHER_SPAWN_SCENE,
    masked: None,
    mobs: &[
        r#"execute in minecraft:the_nether run summon cow -7.5 70 -7.5 {UUID:[I;9,9,31,1],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow -5.5 70 -7.5 {UUID:[I;9,9,31,2],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow -3.5 70 -7.5 {UUID:[I;9,9,31,3],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow -1.5 70 -7.5 {UUID:[I;9,9,31,4],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 0.5 70 -7.5 {UUID:[I;9,9,31,5],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 2.5 70 -7.5 {UUID:[I;9,9,31,6],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 4.5 70 -7.5 {UUID:[I;9,9,31,7],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 6.5 70 -7.5 {UUID:[I;9,9,31,8],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 8.5 70 -7.5 {UUID:[I;9,9,31,9],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_nether run summon cow 10.5 70 -7.5 {UUID:[I;9,9,31,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[],
    script: |session| play_ending(session, &NETHER_SPAWNING, SETUP, SPAWN_KILLS, FROZEN),
};

pub const NETHER_FAR: FarSpawning = FarSpawning {
    wild: &NETHER_SPAWNING,
    entities: "world/dimensions/minecraft/the_nether/entities",
    forced: &["execute in minecraft:the_nether run forceload add -48 -48 63 63"],
    dimension: "minecraft:the_nether",
    chunks: [[-3, 3], [-3, 3]],
};

const END_SPAWN_SCENE: &[&str] = &[
    "gamemode creative",
    "gamerule spawn_mobs true",
    "difficulty normal",
    "execute in minecraft:the_end run fill 19 69 -21 21 69 -19 minecraft:glass",
    "execute in minecraft:the_end run fill 4 69 -11 23 69 -11 minecraft:glass",
    "execute in minecraft:the_end run tp @s 20.5 70 -19.5 0 0",
];

pub const END_SPAWNING: Wild = Wild {
    group: END_SPAWNING_GROUP,
    scene: END_SPAWN_SCENE,
    masked: None,
    mobs: &[
        r#"execute in minecraft:the_end run summon cow 4.5 70 -10.5 {UUID:[I;9,9,32,1],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 6.5 70 -10.5 {UUID:[I;9,9,32,2],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 8.5 70 -10.5 {UUID:[I;9,9,32,3],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 10.5 70 -10.5 {UUID:[I;9,9,32,4],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 12.5 70 -10.5 {UUID:[I;9,9,32,5],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 14.5 70 -10.5 {UUID:[I;9,9,32,6],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 16.5 70 -10.5 {UUID:[I;9,9,32,7],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 18.5 70 -10.5 {UUID:[I;9,9,32,8],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 20.5 70 -10.5 {UUID:[I;9,9,32,9],NoAI:1b,Tags:["wild"]}"#,
        r#"execute in minecraft:the_end run summon cow 22.5 70 -10.5 {UUID:[I;9,9,32,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[],
    script: |session| play_ending(session, &END_SPAWNING, SETUP, SPAWN_KILLS, FROZEN),
};

pub const END_FAR: FarSpawning = FarSpawning {
    wild: &END_SPAWNING,
    entities: "world/dimensions/minecraft/the_end/entities",
    forced: &["execute in minecraft:the_end run forceload add -144 -144 159 -1", "execute in minecraft:the_end run forceload add -144 0 159 159"],
    dimension: "minecraft:the_end",
    chunks: [[-9, 9], [-9, 9]],
};

const NOISE_SPAWN_SCENE: &[&str] = &[
    "gamemode creative",
    "time set midnight",
    "gamerule spawn_mobs true",
    "difficulty normal",
    "fill 88 246 -41 106 247 -41 minecraft:air",
    "fill 88 245 -41 106 245 -41 minecraft:glass",
];

pub const NOISE_SPAWNING: Wild = Wild {
    group: NOISE_SPAWNING_GROUP,
    scene: NOISE_SPAWN_SCENE,
    masked: None,
    mobs: &[
        r#"summon cow 88.5 246 -40.5 {UUID:[I;9,9,33,1],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 90.5 246 -40.5 {UUID:[I;9,9,33,2],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 92.5 246 -40.5 {UUID:[I;9,9,33,3],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 94.5 246 -40.5 {UUID:[I;9,9,33,4],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 96.5 246 -40.5 {UUID:[I;9,9,33,5],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 98.5 246 -40.5 {UUID:[I;9,9,33,6],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 100.5 246 -40.5 {UUID:[I;9,9,33,7],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 102.5 246 -40.5 {UUID:[I;9,9,33,8],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 104.5 246 -40.5 {UUID:[I;9,9,33,9],NoAI:1b,Tags:["wild"]}"#,
        r#"summon cow 106.5 246 -40.5 {UUID:[I;9,9,33,10],NoAI:1b,Tags:["wild"]}"#,
    ],
    looks: &[],
    script: |session| play_ending(session, &NOISE_SPAWNING, NOISE_SETUP, SPAWN_KILLS, &[NOISE_SETTLE]),
};

pub const NOISE_FAR: FarSpawning = FarSpawning {
    wild: &NOISE_SPAWNING,
    entities: "world/dimensions/minecraft/overworld/entities",
    forced: &["forceload add 48 -80 159 31"],
    dimension: "minecraft:overworld",
    chunks: [[3, 9], [-5, 1]],
};

const NOISE_TICK_SCENE: &[&str] = &["gamemode creative", "gamerule spawn_mobs false", "weather rain", "gamerule random_tick_speed 100"];

pub const NOISE_TICKS: Wild = Wild {
    group: NOISE_TICKS_GROUP,
    scene: NOISE_TICK_SCENE,
    masked: None,
    mobs: &[],
    looks: &[],
    script: |session| play_ending(session, &NOISE_TICKS, NOISE_SETUP, &[], &[&["gamerule random_tick_speed 0"], NOISE_SETTLE]),
};

pub const NOISE_TICKS_FAR: FarSpawning = FarSpawning { wild: &NOISE_TICKS, ..NOISE_FAR };

pub fn set_up_far_spawning(pair: &mut Pair, far: &FarSpawning) {
    pair.remove_from_running_worlds(far.entities);
    pair.run_console_answered(&["tick freeze"]);
    pair.run_console_answered(far.forced);
    let [[west, east], [north, south]] = far.chunks;
    for x in west..=east {
        for z in north..=south {
            if x == west || x == east || z == north || z == south {
                pair.run_console_until(&format!("execute in {} if loaded {} 70 {}", far.dimension, x * 16, z * 16), PASSED);
            }
        }
    }
}

pub fn compare(wild: &Wild, vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), wild.group, &[(OPERATOR, wild.script)])
}

const SEEDED_SCENES: [&str; 95] = [
    super::undead_horses::GAZE,
    super::custom_trials::GROUP,
    super::grass_ladders::GROUP,
    super::witch_doses::GROUP,
    super::bed_jumps::GROUP,
    super::bucket_splits::GROUP,
    super::chorus_border::GROUP,
    super::spiked_water::GROUP,
    super::frost_griefing::GROUP,
    super::container_loot::GROUP,
    super::custom_enchantable::GROUP,
    super::gameplay_overrides::GROUP,
    super::lightning_mobs::GROUP,
    super::plant_bonemeal::GROUP,
    super::cold_growth::GROUP,
    super::fire_spread::GROUP,
    super::tick_growth::GROUP,
    super::sapling_growth::GROUP,
    super::looting_drops::GROUP,
    super::anvil_repairs::GROUP,
    super::voice_variants::GROUP,
    super::nautilus_variants::GROUP,
    super::custom_archetypes::GROUP,
    super::den_variants::GROUP,
    super::villager_food::GROUP,
    super::custom_variants::GROUP,
    super::custom_trades::GROUP,
    super::lucky_catch::GROUP,
    super::anvil_wear::GROUP,
    super::food_odds::GROUP,
    super::chance_spawns::GROUP,
    super::weather_timers::GROUP,
    super::struck_copper::GROUP,
    super::icicle_melt::GROUP,
    super::angling::GROUP,
    super::blast_drops::GROUP,
    super::decay_rules::GROUP,
    super::redstone_experiments::GROUP,
    super::falling::GROUP,
    super::crowding::GROUP,
    super::woven::GROUP,
    super::hooked::GROUP,
    super::doused::GROUP,
    super::orb_merges::GROUP,
    super::crit_arrows::GROUP,
    super::thorns::GROUP,
    super::unbreaking::GROUP,
    super::mob_shields::GROUP,
    super::ice_balls::GROUP,
    super::icicles::GROUP,
    super::frostbites::GROUP,
    super::growth::GROUP,
    super::creakings::GROUP,
    super::effect_hooks::GROUP,
    "hopper-blocks",
    "hopper_items",
    "pistons_entities",
    "records",
    "enchanting",
    "bucket-fills",
    super::player_triggers::GROUP,
    "conversions",
    "copper-golems",
    "copper-splits",
    "drowned",
    "fishes",
    "foxes",
    "golems",
    "golem-care",
    "hoglins",
    "nautiluses",
    "phantoms",
    "piglin-brutes",
    "piglins",
    "zombified-piglins",
    "place-structures",
    "polar_bears",
    "spawners",
    "sulfur-cubes",
    "tadpoles",
    "taming",
    "offerings",
    "villager-life",
    "withers",
    "bats",
    "attack-goals",
    "blazes",
    "evokers",
    "breezes",
    "tnt-priming",
    "farms",
    "beehives",
    "shulkers",
    "striders",
    "mob-climbing",
];

const EXACT_ITEM_SCENES: [&str; 3] = ["offerings", "copper-golems", "copper-splits"];

pub fn exact_items(group: &str) -> bool {
    exact_pitches(group) || EXACT_ITEM_SCENES.contains(&group)
}

pub fn exact_pitches(group: &str) -> bool {
    ALL.iter().any(|wild| wild.group == group)
}

pub fn seeded(group: &str) -> bool {
    SEEDED_SCENES.contains(&group) || ALL.iter().any(|wild| wild.group == group)
}

fn play(session: &mut Session, wild: &Wild) {
    play_ending(session, wild, SETUP, &[KILL], THAWED);
}

fn kill_in_phase(session: &mut Session, summoned: u64, kill: &[&str]) {
    let deadly = kill.iter().position(|command| DEADLY.iter().any(|prefix| command.starts_with(prefix))).unwrap_or(0);
    let (before, from) = kill.split_at(deadly);
    run(session, before);
    if let Some((first, rest)) = from.split_first() {
        synced_command(session, first, SETTLE);
        run(session, rest);
    }
    step_ticks_in_phase(session, summoned, DEATH_TICKS);
}

const DEADLY: [&str; 2] = ["kill ", "damage "];

fn play_ending(session: &mut Session, wild: &Wild, setup: &[&str], kills: &[&[&str]], ending: &[&[&str]]) {
    session.transcript.confirm_teleports = true;
    session.transcript.hide_combat_end = true;
    session.transcript.masked_data = wild.masked;
    run(session, setup);
    if !wild.scene.is_empty() {
        run(session, wild.scene);
    }
    let summoned = summon(session, wild.mobs);
    step_ticks_in_phase(session, summoned, FIRST_TICKS);
    run(session, wild.looks);
    step_ticks_in_phase(session, summoned, LAST_TICKS);
    for kill in kills {
        kill_in_phase(session, summoned, kill);
    }
    for commands in ending {
        run(session, commands);
    }
}
