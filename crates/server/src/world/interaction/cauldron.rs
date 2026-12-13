use std::sync::LazyLock;

use calcite_data::{BlockState, CauldronCleaning, CauldronKind, Direction, item_interaction, registry};
use calcite_items::{ItemStack, Patch, Value};

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, item_named, named, sound_event};
use super::super::fluids::FLUID_PICKUP;
use super::super::game_events::{BLOCK_CHANGE, Context};
use super::using::{BlockUse, Fill, FillRule, Hand, Outcome};
use super::{Effect, value, with};

const LEVEL: &str = "level";
const FLUID_PLACE: &str = "minecraft:fluid_place";
const FULL: i32 = 3;
const POTIONS: &str = "minecraft:potion";
const WATER_POTION: &str = "minecraft:water";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const BANNER_PATTERNS: &str = "minecraft:banner_patterns";
const DYED_COLOR: &str = "minecraft:dyed_color";
const REMOVES_DYE: &str = "minecraft:cauldron_can_remove_dye";
const USE_CAULDRON: &str = "minecraft:use_cauldron";
const FILL_CAULDRON: &str = "minecraft:fill_cauldron";
const CLEAN_ARMOR: &str = "minecraft:clean_armor";
const CLEAN_BANNER: &str = "minecraft:clean_banner";
const CLEAN_SHULKER_BOX: &str = "minecraft:clean_shulker_box";

struct Items {
    bucket: u32,
    water_bucket: u32,
    lava_bucket: u32,
    powder_snow_bucket: u32,
    glass_bottle: u32,
    potion: u32,
    shulker_box: u32,
}

static ITEMS: LazyLock<Items> = LazyLock::new(|| Items {
    bucket: item_named("minecraft:bucket"),
    water_bucket: item_named("minecraft:water_bucket"),
    lava_bucket: item_named("minecraft:lava_bucket"),
    powder_snow_bucket: item_named("minecraft:powder_snow_bucket"),
    glass_bottle: item_named("minecraft:glass_bottle"),
    potion: item_named("minecraft:potion"),
    shulker_box: item_named("minecraft:shulker_box"),
});

struct Cauldrons {
    empty: BlockState,
    water: BlockState,
    lava: BlockState,
    powder_snow: BlockState,
}

static CAULDRONS: LazyLock<Cauldrons> = LazyLock::new(|| Cauldrons {
    empty: named("minecraft:cauldron").default_state(),
    water: named("minecraft:water_cauldron").default_state(),
    lava: named("minecraft:lava_cauldron").default_state(),
    powder_snow: named("minecraft:powder_snow_cauldron").default_state(),
});

static WATER: LazyLock<u32> = LazyLock::new(|| {
    registry(POTIONS)
        .and_then(|potions| potions.id_of(WATER_POTION))
        .and_then(|id| u32::try_from(id).ok())
        .expect("vanilla has the water potion")
});

fn sound(name: &'static str) -> u32 {
    sound_event(name)
}

pub fn water_bottle() -> ItemStack {
    let mut stack = ItemStack::new(ITEMS.potion, 1, Patch::default());
    let contents = Value::Record(vec![Value::Reference(*WATER), Value::Absent, Value::List(Vec::new()), Value::Absent]);
    stack.set_component(POTION_CONTENTS, contents);
    stack
}

pub fn is_water_potion(stack: &ItemStack) -> bool {
    stack.component(POTION_CONTENTS).is_some_and(|contents| {
        matches!(contents.field(0), Value::Reference(potion) if *potion == *WATER) && matches!(contents.field(2), Value::List(effects) if effects.is_empty())
    })
}

fn fill_level(state: BlockState) -> i32 {
    value(state, LEVEL).and_then(|level| level.parse().ok()).unwrap_or(0)
}

fn with_level(state: BlockState, level: i32) -> BlockState {
    with(state, LEVEL, &level.to_string())
}

pub fn use_cauldron(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    let Some(stack) = hand.held else {
        return BlockUse::TryEmptyHand;
    };
    let kind = state.block().cauldron();
    let used = match kind {
        CauldronKind::Water if hand.holds_tagged(REMOVES_DYE) => wash_dye(level, state, pos, stack),
        _ => match_item(level, state, pos, stack, kind),
    };
    level.drain_events(effects);
    used
}

fn match_item(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack, kind: CauldronKind) -> BlockUse {
    let item = stack.item;
    let items = &*ITEMS;
    if item == items.water_bucket {
        return empty_bucket(level, pos, stack, with_level(CAULDRONS.water, FULL), "minecraft:item.bucket.empty");
    }
    if item == items.lava_bucket {
        return under_water_or(level, pos, |level| empty_bucket(level, pos, stack, CAULDRONS.lava, "minecraft:item.bucket.empty_lava"));
    }
    if item == items.powder_snow_bucket {
        return under_water_or(level, pos, |level| {
            empty_bucket(level, pos, stack, with_level(CAULDRONS.powder_snow, FULL), "minecraft:item.bucket.empty_powder_snow")
        });
    }
    match kind {
        CauldronKind::Empty if item == items.potion => pour_into_empty(level, pos, stack),
        CauldronKind::Water if item == items.bucket => fill_bucket(level, state, pos, stack, items.water_bucket, "minecraft:item.bucket.fill"),
        CauldronKind::Water if item == items.glass_bottle => fill_bottle(level, state, pos, stack),
        CauldronKind::Water if item == items.potion => pour_into_water(level, state, pos, stack),
        CauldronKind::Water => match item_interaction(item).cleaning {
            CauldronCleaning::Banner => wash_banner(level, state, pos, stack),
            CauldronCleaning::ShulkerBox => wash_shulker_box(level, state, pos, stack),
            CauldronCleaning::None => BlockUse::TryEmptyHand,
        },
        CauldronKind::Lava if item == items.bucket => {
            fill_bucket(level, state, pos, stack, items.lava_bucket, "minecraft:item.bucket.fill_lava")
        }
        CauldronKind::PowderSnow if item == items.bucket => {
            fill_bucket(level, state, pos, stack, items.powder_snow_bucket, "minecraft:item.bucket.fill_powder_snow")
        }
        _ => BlockUse::TryEmptyHand,
    }
}

fn under_water_or(level: &mut Level, pos: Pos, empty: impl FnOnce(&mut Level) -> BlockUse) -> BlockUse {
    if level.block(Direction::Up.relative(pos)).fluid().is_water() { BlockUse::Consumed } else { empty(level) }
}

fn filled(stack: &ItemStack, stat: &'static str, filled: ItemStack) -> Outcome {
    Outcome {
        stat: Some(stat),
        item_used: Some(stack.item),
        fills: Some(Fill { filled, rule: FillRule::Limited }),
        ..Outcome::default()
    }
}

fn empty_bucket(level: &mut Level, pos: Pos, stack: &ItemStack, placed: BlockState, event: &'static str) -> BlockUse {
    let bucket = ItemStack::new(ITEMS.bucket, 1, Patch::default());
    level.set_block(pos, placed, UPDATE_ALL);
    level.play_sound(sound(event), pos, 1.0, 1.0);
    level.block_game_event(FLUID_PLACE, pos, Context::default());
    BlockUse::Used(filled(stack, FILL_CAULDRON, bucket))
}

fn fill_bucket(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack, bucket: u32, event: &'static str) -> BlockUse {
    if state.block().cauldron() != CauldronKind::Lava && fill_level(state) != FULL {
        return BlockUse::TryEmptyHand;
    }
    level.set_block(pos, CAULDRONS.empty, UPDATE_ALL);
    level.play_sound(sound(event), pos, 1.0, 1.0);
    level.block_game_event(FLUID_PICKUP, pos, Context::default());
    BlockUse::Used(filled(stack, USE_CAULDRON, ItemStack::new(bucket, 1, Patch::default())))
}

fn pour_into_empty(level: &mut Level, pos: Pos, stack: &ItemStack) -> BlockUse {
    if !is_water_potion(stack) {
        return BlockUse::TryEmptyHand;
    }
    level.set_block(pos, CAULDRONS.water, UPDATE_ALL);
    level.play_sound(sound("minecraft:item.bottle.empty"), pos, 1.0, 1.0);
    level.block_game_event(FLUID_PLACE, pos, Context::default());
    BlockUse::Used(filled(stack, USE_CAULDRON, ItemStack::new(ITEMS.glass_bottle, 1, Patch::default())))
}

fn pour_into_water(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack) -> BlockUse {
    if fill_level(state) == FULL || !is_water_potion(stack) {
        return BlockUse::TryEmptyHand;
    }
    level.set_block(pos, with_level(state, fill_level(state) + 1), UPDATE_ALL);
    level.play_sound(sound("minecraft:item.bottle.empty"), pos, 1.0, 1.0);
    level.block_game_event(FLUID_PLACE, pos, Context::default());
    BlockUse::Used(Outcome {
        used_after_fill: true,
        ..filled(stack, USE_CAULDRON, ItemStack::new(ITEMS.glass_bottle, 1, Patch::default()))
    })
}

fn fill_bottle(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack) -> BlockUse {
    let outcome = filled(stack, USE_CAULDRON, water_bottle());
    level.lower_fill_level(state, pos);
    level.play_sound(sound("minecraft:item.bottle.fill"), pos, 1.0, 1.0);
    level.block_game_event(FLUID_PICKUP, pos, Context::default());
    BlockUse::Used(outcome)
}

fn wash_dye(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack) -> BlockUse {
    if stack.component(DYED_COLOR).is_none() {
        return BlockUse::TryEmptyHand;
    }
    let mut washed = stack.clone();
    washed.remove_component(DYED_COLOR);
    level.lower_fill_level(state, pos);
    BlockUse::Used(Outcome {
        stat: Some(CLEAN_ARMOR),
        reshapes: Some(washed),
        ..Outcome::default()
    })
}

fn wash_banner(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack) -> BlockUse {
    let Some(Value::List(layers)) = stack.component(BANNER_PATTERNS) else {
        return BlockUse::TryEmptyHand;
    };
    if layers.is_empty() {
        return BlockUse::TryEmptyHand;
    }
    let mut cleaned = stack.transmute_copy(stack.item, 1);
    cleaned.set_component(BANNER_PATTERNS, Value::List(layers[..layers.len() - 1].to_vec()));
    level.lower_fill_level(state, pos);
    BlockUse::Used(Outcome {
        stat: Some(CLEAN_BANNER),
        fills: Some(Fill { filled: cleaned, rule: FillRule::Unlimited }),
        ..Outcome::default()
    })
}

fn wash_shulker_box(level: &mut Level, state: BlockState, pos: Pos, stack: &ItemStack) -> BlockUse {
    let cleaned = stack.transmute_copy(ITEMS.shulker_box, 1);
    level.lower_fill_level(state, pos);
    BlockUse::Used(Outcome {
        stat: Some(CLEAN_SHULKER_BOX),
        fills: Some(Fill { filled: cleaned, rule: FillRule::Unlimited }),
        ..Outcome::default()
    })
}

impl Level {
    pub fn douse_burning_entity(&mut self, state: BlockState, pos: Pos) {
        let watered = if state.block() == CAULDRONS.powder_snow.block() { with_level(CAULDRONS.water, fill_level(state)) } else { state };
        self.lower_fill_level(watered, pos);
    }

    fn lower_fill_level(&mut self, state: BlockState, pos: Pos) {
        let lowered = fill_level(state) - 1;
        let placed = if lowered == 0 { CAULDRONS.empty } else { with_level(state, lowered) };
        self.set_block(pos, placed, UPDATE_ALL);
        self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, Some(placed)));
    }
}
