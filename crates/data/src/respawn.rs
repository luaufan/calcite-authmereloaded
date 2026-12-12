use calcite_nbt::Tag;

use crate::BlockState;
use crate::environment::same_tags;
use crate::tag_flags;

const RESPAWN_FREE: u32 = 1 << 20;
const OPEN_TRAPDOOR: u32 = 1 << 21;
const LIT: u32 = 1 << 22;
const BED: u32 = 1 << 23;
const STRAW_BED: u32 = 1 << 24;
const RESPAWN_ANCHOR: u32 = 1 << 25;
const DANGEROUS: u32 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedRule {
    Bed,
    Straw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedTime {
    Always,
    WhenDark,
    Never,
}

impl BedTime {
    pub fn holds(self, dark_outside: bool) -> bool {
        match self {
            BedTime::Always => true,
            BedTime::WhenDark => dark_outside,
            BedTime::Never => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BedBehavior {
    pub can_sleep: BedTime,
    pub can_set_spawn: BedTime,
    pub destroy_on_use: bool,
    pub destroy_on_leave: bool,
    pub error_message: Option<&'static Tag>,
}

impl BedBehavior {
    pub fn same(&self, other: &BedBehavior) -> bool {
        let same_message = match (self.error_message, other.error_message) {
            (Some(left), Some(right)) => same_tags(left, right),
            (left, right) => left.is_none() && right.is_none(),
        };
        self.can_sleep == other.can_sleep
            && self.can_set_spawn == other.can_set_spawn
            && self.destroy_on_use == other.destroy_on_use
            && self.destroy_on_leave == other.destroy_on_leave
            && same_message
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RespawnRole {
    None,
    Bed(BedRule),
    Anchor,
}

impl BlockState {
    pub fn respawn_role(self) -> RespawnRole {
        if self.rule_flag(BED) {
            RespawnRole::Bed(BedRule::Bed)
        } else if self.rule_flag(STRAW_BED) {
            RespawnRole::Bed(BedRule::Straw)
        } else if self.rule_flag(RESPAWN_ANCHOR) {
            RespawnRole::Anchor
        } else {
            RespawnRole::None
        }
    }

    pub fn can_respawn_inside(self) -> bool {
        self.rule_flag(RESPAWN_FREE)
    }

    pub fn dangerous_to_players(self) -> bool {
        self.rule_flag(DANGEROUS) || self.tag_flag(tag_flags::FIRE) || self.tag_flag(tag_flags::CAMPFIRES) && self.rule_flag(LIT)
    }

    pub fn is_open_trapdoor(self) -> bool {
        self.rule_flag(OPEN_TRAPDOOR)
    }

    pub fn climbable_through(self) -> bool {
        self.tag_flag(tag_flags::CLIMBABLE) || self.rule_flag(OPEN_TRAPDOOR)
    }

    pub fn invalid_spawn_inside(self) -> bool {
        self.tag_flag(tag_flags::INVALID_SPAWN_INSIDE)
    }
}
