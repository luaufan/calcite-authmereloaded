use crate::generated::{BLOCK_FLUID_RULES, BUCKETS, EMPTY_BUCKET, FLUID_LEGACY_BLOCKS, FLUID_RULES, STATE_FLUIDS};
use crate::tag_flags;
use crate::{Block, BlockState};

const SOLID: u16 = 1 << 8;
const REPLACEABLE_BY_FLUID: u16 = 2 << 8;
const LIQUID: u16 = 4 << 8;
const FULL_AMOUNT: u8 = 8;

pub(crate) struct FluidRules {
    pub(crate) flowing: bool,
    pub(crate) delay: [i32; 2],
    pub(crate) slope: [i32; 2],
    pub(crate) drop_off: [i32; 2],
    pub(crate) bucket: u32,
    pub(crate) pickup_sound: i32,
    pub(crate) explosion_resistance: f32,
    pub(crate) drag: f32,
    pub(crate) fall_distance_multiplier: f32,
    pub(crate) dripstone_transfer: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiquidContainer {
    None,
    Waterlogged,
    Barrier,
    Slab,
    Campfire,
    Candle,
    DriedGhast,
    Refuses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupRule {
    None,
    Liquid,
    Waterlogged,
    Barrier,
    BubbleColumn,
    PowderSnow,
}

pub(crate) struct BlockFluidRules {
    pub(crate) container: LiquidContainer,
    pub(crate) pickup: PickupRule,
    pub(crate) pickup_item: i32,
    pub(crate) pickup_sound: i32,
    pub(crate) ice: bool,
}

pub struct BucketPickup {
    pub rule: PickupRule,
    pub item: u32,
    pub sound: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BucketKind {
    Plain,
    Mob { entity: u32, empty_sound: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub fluid: FluidType,
    pub kind: BucketKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FluidType(pub(crate) u8);

impl FluidType {
    pub const EMPTY: FluidType = FluidType(0);

    pub fn from_id(id: u32) -> Option<FluidType> {
        u8::try_from(id).ok().filter(|&id| usize::from(id) < FLUID_RULES.len()).map(FluidType)
    }

    pub fn id(self) -> u32 {
        u32::from(self.0)
    }

    fn rules(self) -> &'static FluidRules {
        &FLUID_RULES[usize::from(self.0)]
    }

    pub fn is_empty(self) -> bool {
        !self.rules().flowing
    }

    pub fn tick_delay(self, fast_lava: bool) -> i32 {
        self.rules().delay[usize::from(fast_lava)]
    }

    pub fn slope_find_distance(self, fast_lava: bool) -> i32 {
        self.rules().slope[usize::from(fast_lava)]
    }

    pub fn drop_off(self, fast_lava: bool) -> i32 {
        self.rules().drop_off[usize::from(fast_lava)]
    }

    pub fn explosion_resistance(self) -> f32 {
        self.rules().explosion_resistance
    }

    pub fn drag(self) -> f32 {
        self.rules().drag
    }

    pub fn fall_distance_multiplier(self) -> f32 {
        self.rules().fall_distance_multiplier
    }

    pub fn dripstone_transfer_probability(self) -> Option<f64> {
        self.rules().dripstone_transfer
    }

    pub fn is_water(self) -> bool {
        tag_flags::FLUID_FLAGS.has(self.id() as usize, tag_flags::WATER)
    }

    pub fn is_lava(self) -> bool {
        tag_flags::FLUID_FLAGS.has(self.id() as usize, tag_flags::LAVA)
    }

    pub fn is_swimmable(self) -> bool {
        tag_flags::FLUID_FLAGS.has(self.id() as usize, tag_flags::SWIMMABLE)
    }

    pub fn is_entity_floatable(self) -> bool {
        tag_flags::FLUID_FLAGS.has(self.id() as usize, tag_flags::ENTITY_FLOATABLE)
    }

    pub fn bubble_column_can_occupy(self) -> bool {
        tag_flags::FLUID_FLAGS.has(self.id() as usize, tag_flags::BUBBLE_COLUMN_CAN_OCCUPY)
    }

    pub fn bucket(self) -> u32 {
        self.rules().bucket
    }

    pub fn pickup_sound(self) -> Option<u32> {
        u32::try_from(self.rules().pickup_sound).ok()
    }

    pub fn source_state(self) -> FluidState {
        FluidState {
            kind: self,
            amount: FULL_AMOUNT,
            source: true,
        }
    }

    pub fn flowing_state(self, amount: u8) -> FluidState {
        FluidState {
            kind: self,
            amount,
            source: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FluidState {
    kind: FluidType,
    amount: u8,
    source: bool,
}

impl FluidState {
    pub const EMPTY: FluidState = FluidState {
        kind: FluidType::EMPTY,
        amount: 0,
        source: false,
    };

    pub fn kind(self) -> FluidType {
        self.kind
    }

    pub fn amount(self) -> u8 {
        self.amount
    }

    pub fn is_falling(self) -> bool {
        !self.source && self.amount == FULL_AMOUNT
    }

    pub fn is_empty(self) -> bool {
        self.kind.is_empty()
    }

    pub fn is_source(self) -> bool {
        self.source
    }

    pub fn is_full(self) -> bool {
        self.amount == FULL_AMOUNT
    }

    pub fn own_height(self) -> f32 {
        f32::from(self.amount) / 9.0
    }

    pub fn legacy_block(self) -> BlockState {
        let slot = usize::from(self.amount) * 2 + usize::from(self.source);
        BlockState::from_id(FLUID_LEGACY_BLOCKS[usize::from(self.kind.0)][slot]).unwrap_or(BlockState::AIR)
    }
}

impl BlockState {
    pub fn fluid_state(self) -> FluidState {
        let packed = STATE_FLUIDS[usize::from(self.id())];
        FluidState {
            kind: FluidType((packed & 7) as u8),
            amount: ((packed >> 3) & 15) as u8,
            source: packed & 128 != 0,
        }
    }

    pub fn is_solid(self) -> bool {
        STATE_FLUIDS[usize::from(self.id())] & SOLID != 0
    }

    pub fn can_be_replaced_by_fluid(self) -> bool {
        STATE_FLUIDS[usize::from(self.id())] & REPLACEABLE_BY_FLUID != 0
    }

    pub fn is_liquid(self) -> bool {
        STATE_FLUIDS[usize::from(self.id())] & LIQUID != 0
    }
}

impl Block {
    fn fluid_rules(self) -> &'static BlockFluidRules {
        &BLOCK_FLUID_RULES[usize::from(self.id())]
    }

    pub fn liquid_container(self) -> LiquidContainer {
        self.fluid_rules().container
    }

    pub fn bucket_pickup(self) -> Option<BucketPickup> {
        let rules = self.fluid_rules();
        (rules.pickup != PickupRule::None).then(|| BucketPickup {
            rule: rules.pickup,
            item: u32::try_from(rules.pickup_item).unwrap_or(0),
            sound: u32::try_from(rules.pickup_sound).ok(),
        })
    }

    pub fn is_ice(self) -> bool {
        self.fluid_rules().ice
    }

    pub fn is_washed_away_by_fluids(self) -> bool {
        tag_flags::BLOCK_FLAGS.has(usize::from(self.id()), tag_flags::WASHED_AWAY)
    }

    pub fn enables_bubble_column_push_up(self) -> bool {
        tag_flags::BLOCK_FLAGS.has(usize::from(self.id()), tag_flags::PUSH_UP)
    }

    pub fn enables_bubble_column_drag_down(self) -> bool {
        tag_flags::BLOCK_FLAGS.has(usize::from(self.id()), tag_flags::DRAG_DOWN)
    }
}

pub fn bucket(item: u32) -> Option<Bucket> {
    BUCKETS.iter().find(|(id, _)| *id == item).map(|(_, bucket)| *bucket)
}

pub fn empty_bucket() -> u32 {
    EMPTY_BUCKET
}
