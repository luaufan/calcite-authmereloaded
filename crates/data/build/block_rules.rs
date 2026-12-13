use std::env;
use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use crate::extractor::Extraction;
use crate::read_json;

pub const EXTRACTION: Extraction = Extraction { source: "build/BlockBehaviors.java", outputs: &["block_behaviors.json"] };
const DEFAULT_HOOK_CLASSES: [&str; 2] = ["BlockBehaviour", "Block"];
const PORTED_HOOKS: [(&str, usize, &[&str]); 5] = [
    ("neighborChanged", 3, &[
        "AbstractSkullBlock", "BaseRailBlock", "BellBlock", "BigDripleafBlock", "CommandBlock", "CopperBulbBlock",
        "CrafterBlock", "DiodeBlock", "DispenserBlock", "DoorBlock", "FenceGateBlock", "FrostedIceBlock", "HopperBlock", "JukeboxBlock",
        "LiquidBlock", "NoteBlock", "PistonBaseBlock", "PistonHeadBlock", "RedstoneLampBlock", "RedstoneTorchBlock",
        "RedstoneWireBlock", "ShelfBlock", "SpongeBlock", "StructureBlock", "TestBlock", "TntBlock", "TrapDoorBlock",
    ]),
    ("onPlace", 4, &[
        "BaseFireBlock", "BaseRailBlock", "BrushableBlock", "CarvedPumpkinBlock", "ComposterBlock", "CopperBulbBlock",
        "CoralFanBlock", "CoralPlantBlock", "CoralWallFanBlock", "DetectorRailBlock", "DiodeBlock", "FallingBlock",
        "FireBlock", "FrogspawnBlock", "FrostedIceBlock", "HopperBlock", "LightningRodBlock", "LiquidBlock",
        "ObserverBlock", "PistonBaseBlock", "PotentSulfurBlock", "RedstoneTorchBlock", "RedstoneWireBlock",
        "ScaffoldingBlock", "SculkSensorBlock", "ShelfBlock", "SnifferEggBlock", "SpongeBlock", "TargetBlock",
        "TntBlock", "TripWireBlock", "TurtleEggBlock", "WetSpongeBlock",
    ]),
    ("affectNeighborsAfterRemoval", 5, &[
        "AbstractFurnaceBlock", "BarrelBlock", "BasePressurePlateBlock", "BaseRailBlock", "BrewingStandBlock",
        "ButtonBlock", "ChestBlock", "ChiseledBookShelfBlock", "CopperGolemStatueBlock", "CrafterBlock",
        "CreakingHeartBlock", "DecoratedPotBlock", "DiodeBlock", "DispenserBlock", "HopperBlock", "JukeboxBlock",
        "LecternBlock", "LeverBlock", "LightningRodBlock", "ObserverBlock", "PistonHeadBlock", "RedstoneTorchBlock",
        "RedstoneWireBlock", "SculkSensorBlock", "ShelfBlock", "ShulkerBoxBlock", "TripWireBlock", "TripWireHookBlock",
    ]),
    ("updateIndirectNeighbourShapes", 6, &["RedstoneWireBlock"]),
    ("spawnAfterBreak", 7, &[
        "DropExperienceBlock", "DropExperienceEntityBlock", "InfestedBlock", "RedStoneOreBlock", "SpawnerBlock",
    ]),
];
const PARTICLES: usize = 8;
const ENTITY_PARTICLES: usize = 9;
const FALL_ON: usize = 10;
const FALL_REDUCTION: usize = 11;
const FALL_DELAY: usize = 12;
const FALLING_CLASS: usize = 13;
const TURNS_INTO: usize = 14;
const BOUNCE_RESTITUTION: usize = 15;
const BOUNCE_ON: usize = 16;
const FELL_FROM: usize = 17;
const FELL_FROM_RULES: [(&str, &str); 9] = [
    ("BlockBehaviour", "OtherClimbable"),
    ("LadderBlock", "Ladder"),
    ("TrapDoorBlock", "Ladder"),
    ("ScaffoldingBlock", "Scaffolding"),
    ("VineBlock", "Vines"),
    ("WeepingVinesBlock", "WeepingVines"),
    ("WeepingVinesPlantBlock", "WeepingVines"),
    ("TwistingVinesBlock", "TwistingVines"),
    ("TwistingVinesPlantBlock", "TwistingVines"),
];
const BOUNCE_RULES: [(&str, &str); 2] = [("Block", "Silent"), ("ShelfMushroomBlock", "ShelfMushroom")];
const HURTING_FALLS: [&str; 1] = ["AnvilBlock"];
const QUIET_FALLS: [&str; 2] = ["FallingBlock", ""];
const FALL_RULES: [(&str, &str); 9] = [
    ("Block", "Default"),
    ("HayBlock", "Hay"),
    ("SlimeBlock", "Slime"),
    ("HoneyBlock", "Honey"),
    ("FarmlandBlock", "Farmland"),
    ("TurtleEggBlock", "TurtleEgg"),
    ("PointedDripstoneBlock", "Stalagmite"),
    ("IcicleBlock", "Stalagmite"),
    ("PowderSnowBlock", "PowderSnow"),
];
const DESTROY_EVENT: i32 = 2001;
const STRAW_BED_DESTROY_EVENT: i32 = 2014;
const NO_EVENT: i32 = -1;
const SHAPE_RULES: [(&str, &str); 110] = [
    ("BlockBehaviour", "Keep"),
    ("BarrierBlock", "Waterlogged"),
    ("LightBlock", "Waterlogged"),
    ("SlabBlock", "Waterlogged"),
    ("FenceBlock", "Fence"),
    ("WallBlock", "Wall"),
    ("IronBarsBlock", "Bars"),
    ("StairBlock", "Stairs"),
    ("SnowyBlock", "Snowy"),
    ("DoorBlock", "Door"),
    ("FenceGateBlock", "FenceGate"),
    ("AbstractBedBlock", "Bed"),
    ("BaseTorchBlock", "Torch"),
    ("WallTorchBlock", "WallTorch"),
    ("FaceAttachedHorizontalDirectionalBlock", "FaceAttached"),
    ("SnowLayerBlock", "SnowLayer"),
    ("RedstoneWallTorchBlock", "WallTorch"),
    ("RedstoneWireBlock", "Wire"),
    ("RepeaterBlock", "Diode"),
    ("ComparatorBlock", "Diode"),
    ("NoteBlock", "Note"),
    ("BasePressurePlateBlock", "Plate"),
    ("ObserverBlock", "Keep"),
    ("ChestBlock", "Chest"),
    ("PistonHeadBlock", "PistonHead"),
    ("AttachedStemBlock", "AttachedStem"),
    ("SugarCaneBlock", "SugarCane"),
    ("CactusBlock", "Cactus"),
    ("BambooStalkBlock", "Bamboo"),
    ("BambooSaplingBlock", "BambooSapling"),
    ("GrowingPlantHeadBlock", "PlantHead"),
    ("GrowingPlantBodyBlock", "PlantBody"),
    ("CocoaBlock", "Cocoa"),
    ("VegetationBlock", "Vegetation"),
    ("SeagrassBlock", "Seagrass"),
    ("DoublePlantBlock", "DoublePlant"),
    ("MangrovePropaguleBlock", "Propagule"),
    ("FireBlock", "Fire"),
    ("SoulFireBlock", "SoulFire"),
    ("VineBlock", "Vine"),
    ("FarmlandBlock", "Farmland"),
    ("LeavesBlock", "Leaves"),
    ("CoralBlock", "Coral"),
    ("BaseCoralPlantTypeBlock", "DeadCoral"),
    ("CoralPlantBlock", "CoralPlant"),
    ("CoralFanBlock", "CoralPlant"),
    ("BaseCoralWallFanBlock", "DeadCoralWallFan"),
    ("CoralWallFanBlock", "CoralWallFan"),
    ("LiquidBlock", "Liquid"),
    ("BubbleColumnBlock", "BubbleColumn"),
    ("TrapDoorBlock", "Waterlogged"),
    ("EnderChestBlock", "Waterlogged"),
    ("WaterloggedTransparentBlock", "Waterlogged"),
    ("ConduitBlock", "Waterlogged"),
    ("HeavyCoreBlock", "Waterlogged"),
    ("LightningRodBlock", "Waterlogged"),
    ("DecoratedPotBlock", "Waterlogged"),
    ("CopperGolemStatueBlock", "Waterlogged"),
    ("MangroveRootsBlock", "Waterlogged"),
    ("DriedGhastBlock", "Waterlogged"),
    ("ShelfBlock", "Waterlogged"),
    ("CandleBlock", "Waterlogged"),
    ("SculkSensorBlock", "Waterlogged"),
    ("SculkShriekerBlock", "Waterlogged"),
    ("ChainBlock", "Waterlogged"),
    ("LadderBlock", "WallAttached"),
    ("WallSignBlock", "WallAttached"),
    ("WallBannerBlock", "WallAttached"),
    ("StandingSignBlock", "FloorAttached"),
    ("BannerBlock", "FloorAttached"),
    ("CakeBlock", "FloorAttached"),
    ("CandleCakeBlock", "FloorAttached"),
    ("FlowerPotBlock", "FloorAttached"),
    ("CeilingHangingSignBlock", "CeilingAttached"),
    ("HangingRootsBlock", "CeilingAttached"),
    ("SporeBlossomBlock", "CeilingAttached"),
    ("WallHangingSignBlock", "WallHangingSign"),
    ("LanternBlock", "Lantern"),
    ("AbstractCrystalClusterBlock", "Amethyst"),
    ("CarpetBlock", "Supported"),
    ("SeaPickleBlock", "Supported"),
    ("ShelfMushroomBlock", "WallAttached"),
    ("HangingMossBlock", "HangingMoss"),
    ("TripWireBlock", "Tripwire"),
    ("TripWireHookBlock", "WallAttached"),
    ("NetherPortalBlock", "NetherPortal"),
    ("CampfireBlock", "Campfire"),
    ("CopperChestBlock", "CopperChest"),
    ("BaseRailBlock", "Waterlogged"),
    ("BellBlock", "Bell"),
    ("HugeMushroomBlock", "HugeMushroom"),
    ("FallingBlock", "Falling"),
    ("BrushableBlock", "Brushable"),
    ("ConcretePowderBlock", "ConcretePowder"),
    ("ScaffoldingBlock", "Scaffolding"),
    ("SpeleothemBlock", "Speleothem"),
    ("MultifaceBlock", "Multiface"),
    ("BeehiveBlock", "Beehive"),
    ("JukeboxBlock", "Jukebox"),
    ("BigDripleafBlock", "BigDripleaf"),
    ("BigDripleafStemBlock", "BigDripleafStem"),
    ("ChorusFlowerBlock", "ChorusFlower"),
    ("ChorusPlantBlock", "ChorusPlant"),
    ("CreakingHeartBlock", "CreakingHeart"),
    ("FrogspawnBlock", "Frogspawn"),
    ("MossyCarpetBlock", "MossyCarpet"),
    ("PathBlock", "Path"),
    ("PitcherCropBlock", "PitcherCrop"),
    ("PotentSulfurBlock", "PotentSulfur"),
    ("SmallDripleafBlock", "SmallDripleaf"),
];
const DANGEROUS: u32 = 1 << 30;
const DANGEROUS_BLOCKS: [&str; 7] = [
    "minecraft:lava",
    "minecraft:magma_block",
    "minecraft:lava_cauldron",
    "minecraft:wither_rose",
    "minecraft:sweet_berry_bush",
    "minecraft:cactus",
    "minecraft:powder_snow",
];
const CONNECTION_EXCEPTION: u32 = 1 << 19;
const COLLISION_FULL: u32 = 2;
const SUFFOCATING: u32 = 1 << 31;
const SUFFOCATING_BY_TAG: u32 = 1 << 11;
const SUFFOCATES_BY_TAG: i64 = 0;
const SUFFOCATES: i64 = 1;
const LEAVES: u32 = 128;
const CONNECTION_EXCEPTIONS: [&str; 5] = [
    "minecraft:barrier",
    "minecraft:carved_pumpkin",
    "minecraft:jack_o_lantern",
    "minecraft:melon",
    "minecraft:pumpkin",
];

pub fn generate(
    state_count: usize,
    out: &mut String,
) {
    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let extracted = Path::new(&out_dir).join(EXTRACTION.outputs[0]);
    let behaviors = read_json(&extracted);
    let blocks = behaviors["blocks"].as_array().expect("extracted blocks are a list");
    let names: Vec<&str> = blocks
        .iter()
        .map(|block| block[0].as_str().expect("a block starts with its name"))
        .collect();
    let mut block_flags = vec![0u32; blocks.len()];
    let named = CONNECTION_EXCEPTIONS
        .iter()
        .map(|name| (name, CONNECTION_EXCEPTION))
        .chain(DANGEROUS_BLOCKS.iter().map(|name| (name, DANGEROUS)));
    for (name, flag) in named {
        let id = names
            .iter()
            .position(|known| known == name)
            .unwrap_or_else(|| panic!("the block {name} exists"));
        block_flags[id] |= flag;
    }
    let block_table: Vec<String> = blocks.iter().map(block_rules).collect();
    let states = behaviors["states"].as_array().expect("extracted states are a list");
    assert_eq!(states.len(), state_count, "the extractor and blocks.json disagree on the state count");
    let state_table: Vec<String> = states
        .iter()
        .map(|state| {
            let fields: Vec<i64> = state
                .as_array()
                .expect("an extracted state is a list")
                .iter()
                .map(|field| field.as_i64().expect("state fields are numbers"))
                .collect();
            let [flags, sturdy, covers, block_entity, signals, block, suffocation] = fields[..] else {
                panic!("an extracted state is [flags, sturdy, covers, block entity, signals, block, suffocation]");
            };
            let mut flags = flags as u32 | block_flags[block as usize];
            match suffocation {
                SUFFOCATES_BY_TAG if flags & COLLISION_FULL != 0 => flags |= SUFFOCATING_BY_TAG,
                SUFFOCATES => flags |= SUFFOCATING,
                _ => {}
            }
            if flags & LEAVES != 0 {
                flags |= CONNECTION_EXCEPTION;
            }
            format!(
                "StateRules {{ flags: {flags}, sturdy: {sturdy}, covers: {covers}, block_entity: {block_entity}, signals: {signals} }}"
            )
        })
        .collect();
    writeln!(
        out,
        "pub static STATE_RULES: [StateRules; {}] = [{}];",
        state_table.len(),
        state_table.join(",")
    )
    .unwrap();
    let max_chunk = behaviors["maxChunk"].as_i64().expect("the chunk coordinate limit is a number");
    writeln!(out, "pub const MAX_CHUNK_COORDINATE: i32 = {max_chunk};").unwrap();
    writeln!(
        out,
        "pub static BLOCK_RULES: [BlockRules; {}] = [{}];",
        block_table.len(),
        block_table.join(",")
    )
    .unwrap();
}

fn block_rules(block: &Value) -> String {
    let fields = block.as_array().expect("an extracted block is a list");
    let has_loot = fields[1].as_bool().expect("the loot flag is a boolean");
    let class = |index: usize| fields[index].as_str().expect("hook classes are names");
    let shape = crate::unmapped::mapped(&SHAPE_RULES, "the shape", class(2));
    for (hook, index, ported) in PORTED_HOOKS {
        let owner = class(index);
        assert!(
            DEFAULT_HOOK_CLASSES.contains(&owner) || ported.contains(&owner),
            "{} takes {hook} from {owner}, which is not ported",
            fields[0]
        );
    }
    let destroy_event = match (class(PARTICLES), class(ENTITY_PARTICLES)) {
        ("Block", "Block") => DESTROY_EVENT,
        ("StrawBedBlock", "Block") => STRAW_BED_DESTROY_EVENT,
        ("Block", "BaseFireBlock") => NO_EVENT,
        other => panic!("{} spawns destroy particles from {other:?}, which is not ported", fields[0]),
    };
    let fall = crate::unmapped::mapped(&FALL_RULES, "fallOn", class(FALL_ON));
    let reduction = fields[FALL_REDUCTION].as_i64().expect("the fall reduction is float bits") as u32;
    let fall_delay = fields[FALL_DELAY].as_i64().expect("the fall delay is a number");
    let hurts = match class(FALLING_CLASS) {
        falling if HURTING_FALLS.contains(&falling) => true,
        falling if QUIET_FALLS.contains(&falling) => false,
        other => panic!("{} changes its falling block from {other}, which is not ported", fields[0]),
    };
    let turns_into = fields[TURNS_INTO].as_i64().expect("the block it turns into is a number");
    let restitution = fields[BOUNCE_RESTITUTION].as_i64().expect("the bounce restitution is float bits") as u32;
    let bounce = BOUNCE_RULES
        .iter()
        .find(|(name, _)| *name == class(BOUNCE_ON))
        .map(|(_, rule)| rule)
        .unwrap_or_else(|| panic!("{} bounces with {}, which is not ported", fields[0], class(BOUNCE_ON)));
    let fell_from = crate::unmapped::mapped(&FELL_FROM_RULES, "getFellFromLocation", class(FELL_FROM));
    format!(
        "BlockRules {{ shape: ShapeRule::{shape}, has_loot: {has_loot}, destroy_event: {destroy_event}, fall: FallRule::{fall}, fall_reduction: f32::from_bits({reduction}), fall_delay: {fall_delay}, hurts_falling: {hurts}, turns_into: {turns_into}, bounce_restitution: f32::from_bits({restitution}), bounce: BounceRule::{bounce}, fell_from: FellFromRule::{fell_from} }}"
    )
}
