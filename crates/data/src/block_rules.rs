use crate::generated::{BLOCK_RULES, STATE_RULES};
use crate::tag_flags;
use crate::{Block, BlockState};

const SOLID_RENDER: u32 = 1;
const COLLISION_FULL: u32 = 2;
const ANALOG_OUTPUT: u32 = 4;
const CONDUCTOR: u32 = 8;
const BLOCK_ENTITY: u32 = 16;
const STAIRS: u32 = 32;
const BARS: u32 = 64;
const WALL_BLOCK: u32 = 256;
const FENCE_GATE: u32 = 512;
const CONNECTION_EXCEPTION: u32 = 1 << 19;
const SUFFOCATING: u32 = 1 << 31;
const SUFFOCATING_BY_TAG: u32 = 1 << 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeRule {
    Keep,
    Waterlogged,
    Fence,
    Wall,
    Bars,
    Stairs,
    Snowy,
    Door,
    FenceGate,
    Bed,
    Torch,
    WallTorch,
    FaceAttached,
    SnowLayer,
    Wire,
    Diode,
    Note,
    Plate,
    Chest,
    PistonHead,
    AttachedStem,
    SugarCane,
    Cactus,
    Bamboo,
    BambooSapling,
    PlantHead,
    PlantBody,
    Cocoa,
    Vegetation,
    Seagrass,
    DoublePlant,
    Propagule,
    Fire,
    SoulFire,
    Vine,
    Farmland,
    Leaves,
    Coral,
    DeadCoral,
    CoralPlant,
    DeadCoralWallFan,
    CoralWallFan,
    Liquid,
    BubbleColumn,
    WallAttached,
    FloorAttached,
    CeilingAttached,
    WallHangingSign,
    Lantern,
    Amethyst,
    Supported,
    Campfire,
    CopperChest,
    Bell,
    HugeMushroom,
    Falling,
    Brushable,
    ConcretePowder,
    Scaffolding,
    Speleothem,
    Multiface,
    HangingMoss,
    Tripwire,
    NetherPortal,
    Beehive,
    Jukebox,
    BigDripleaf,
    BigDripleafStem,
    ChorusFlower,
    ChorusPlant,
    CreakingHeart,
    Frogspawn,
    MossyCarpet,
    Path,
    PitcherCrop,
    PotentSulfur,
    SmallDripleaf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallTest {
    Post,
    North,
    East,
    South,
    West,
}

pub(crate) struct StateRules {
    pub(crate) flags: u32,
    pub(crate) sturdy: u8,
    pub(crate) covers: u8,
    pub(crate) block_entity: i16,
    pub(crate) signals: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallRule {
    Default,
    Hay,
    Slime,
    Honey,
    Farmland,
    TurtleEgg,
    Stalagmite,
    PowderSnow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BounceRule {
    Silent,
    ShelfMushroom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FellFromRule {
    Ladder,
    Vines,
    WeepingVines,
    TwistingVines,
    Scaffolding,
    OtherClimbable,
}

pub(crate) struct BlockRules {
    pub(crate) shape: ShapeRule,
    pub(crate) has_loot: bool,
    pub(crate) destroy_event: i32,
    pub(crate) fall: FallRule,
    pub(crate) fall_reduction: f32,
    pub(crate) fall_delay: i32,
    pub(crate) hurts_falling: bool,
    pub(crate) turns_into: i32,
    pub(crate) bounce_restitution: f32,
    pub(crate) bounce: BounceRule,
    pub(crate) fell_from: FellFromRule,
}

impl Block {
    pub fn shape_rule(self) -> ShapeRule {
        self.rules().shape
    }

    pub fn has_loot_table(self) -> bool {
        self.rules().has_loot
    }

    pub fn fall_rule(self) -> FallRule {
        self.rules().fall
    }

    pub fn fall_distance_reduction(self) -> f32 {
        self.rules().fall_reduction
    }

    pub fn fall_delay(self) -> Option<i32> {
        let delay = self.rules().fall_delay;
        (delay >= 0).then_some(delay)
    }

    pub fn hurts_when_falling(self) -> bool {
        self.rules().hurts_falling
    }

    pub fn bounce_restitution(self) -> f32 {
        self.rules().bounce_restitution
    }

    pub fn bounce_rule(self) -> BounceRule {
        self.rules().bounce
    }

    pub fn fell_from_rule(self) -> FellFromRule {
        self.rules().fell_from
    }

    pub fn turns_into(self) -> Option<Block> {
        u16::try_from(self.rules().turns_into).ok().and_then(Block::from_id)
    }

    pub fn destroy_event(self) -> Option<i32> {
        let event = self.rules().destroy_event;
        (event >= 0).then_some(event)
    }

    fn rules(self) -> &'static BlockRules {
        &BLOCK_RULES[usize::from(self.id())]
    }
}

impl BlockState {
    pub fn is_solid_render(self) -> bool {
        self.rule_flag(SOLID_RENDER)
    }

    pub fn is_collision_shape_full_block(self) -> bool {
        self.rule_flag(COLLISION_FULL)
    }

    pub fn has_analog_output_signal(self) -> bool {
        self.rule_flag(ANALOG_OUTPUT)
    }

    pub fn is_redstone_conductor(self) -> bool {
        self.rule_flag(CONDUCTOR)
    }

    pub fn is_suffocating(self) -> bool {
        self.rule_flag(SUFFOCATING) || self.rule_flag(SUFFOCATING_BY_TAG) && self.tag_flag(tag_flags::CAUSES_SUFFOCATION)
    }

    pub fn has_block_entity(self) -> bool {
        self.rule_flag(BLOCK_ENTITY)
    }

    pub fn signal(self, direction: Direction) -> i32 {
        ((self.state_rules().signals >> (direction as u32 * 8)) & 15) as i32
    }

    pub fn direct_signal(self, direction: Direction) -> i32 {
        ((self.state_rules().signals >> (direction as u32 * 8 + 4)) & 15) as i32
    }

    pub fn block_entity_type(self) -> Option<u16> {
        u16::try_from(self.state_rules().block_entity).ok()
    }

    pub fn is_stairs(self) -> bool {
        self.rule_flag(STAIRS)
    }

    pub fn is_iron_bars(self) -> bool {
        self.rule_flag(BARS)
    }

    pub fn is_wall_block(self) -> bool {
        self.rule_flag(WALL_BLOCK)
    }

    pub fn is_fence_gate(self) -> bool {
        self.rule_flag(FENCE_GATE)
    }

    pub fn in_rails(self) -> bool {
        self.tag_flag(tag_flags::RAILS)
    }

    pub fn resets_fall_damage(self) -> bool {
        self.tag_flag(tag_flags::FALL_DAMAGE_RESETTING)
    }

    pub fn in_fences(self) -> bool {
        self.tag_flag(tag_flags::FENCES)
    }

    pub fn in_wooden_fences(self) -> bool {
        self.tag_flag(tag_flags::WOODEN_FENCES)
    }

    pub fn in_walls(self) -> bool {
        self.tag_flag(tag_flags::WALLS)
    }

    pub fn in_wall_post_override(self) -> bool {
        self.tag_flag(tag_flags::WALL_POST_OVERRIDE)
    }

    pub fn in_snow(self) -> bool {
        self.tag_flag(tag_flags::SNOW)
    }

    pub fn blocks_motion_in_heightmap(self) -> bool {
        self.tag_flag(tag_flags::HEIGHTMAP_MOTION)
    }

    pub fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.tag_flag(tag_flags::HEIGHTMAP_MOTION_NO_LEAVES)
    }

    pub fn is_exception_for_connection(self) -> bool {
        self.rule_flag(CONNECTION_EXCEPTION) || self.tag_flag(tag_flags::SHULKER_BOXES)
    }

    pub fn is_face_sturdy(self, direction: Direction) -> bool {
        self.state_rules().sturdy & (1 << direction as u8) != 0
    }

    pub fn covers_wall_test(self, test: WallTest) -> bool {
        self.state_rules().covers & (1 << test as u8) != 0
    }

    pub fn fluid_block(self) -> BlockState {
        self.fluid_state().legacy_block()
    }

    pub(crate) fn rule_flag(self, flag: u32) -> bool {
        self.state_rules().flags & flag != 0
    }

    fn state_rules(self) -> &'static StateRules {
        &STATE_RULES[usize::from(self.id())]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    pub fn offset(self) -> [i32; 3] {
        match self {
            Direction::Down => [0, -1, 0],
            Direction::Up => [0, 1, 0],
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::West => [-1, 0, 0],
            Direction::East => [1, 0, 0],
        }
    }

    pub fn relative(self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        let [dx, dy, dz] = self.offset();
        [x + dx, y + dy, z + dz]
    }

    pub fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }

    pub fn is_horizontal(self) -> bool {
        !matches!(self, Direction::Down | Direction::Up)
    }

    pub fn axis(self) -> usize {
        match self {
            Direction::West | Direction::East => 0,
            Direction::Down | Direction::Up => 1,
            Direction::North | Direction::South => 2,
        }
    }

    pub fn clockwise(self) -> Direction {
        match self {
            Direction::North => Direction::East,
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
            vertical => vertical,
        }
    }

    pub fn counter_clockwise(self) -> Direction {
        match self {
            Direction::North => Direction::West,
            Direction::West => Direction::South,
            Direction::South => Direction::East,
            Direction::East => Direction::North,
            vertical => vertical,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }

    pub fn from_name(name: &str) -> Option<Direction> {
        Direction::ALL.into_iter().find(|direction| direction.name() == name)
    }
}
