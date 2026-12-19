mod behaviour;
mod cursor;
mod spreader;

use std::sync::OnceLock;

use calcite_data::{Block, BlockState, Direction, registry};

use crate::feature::blocks::{block, flag, tag};
use crate::feature::defs::SculkPatchDef;
use crate::feature::kinds::multiface::Spreader;
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::region::Region;
use crate::feature::traits::fluid;
use crate::tags::BlockTag;

pub use cursor::Cursor;
pub use spreader::SculkSpreader;

const SOUND_EVENTS: &str = "minecraft:sound_event";
const SPREAD_SOUND: &str = "minecraft:block.sculk.spread";

pub trait SculkLevel: FeatureLevel {
    fn play_sound(&mut self, position: [i32; 3], event: calcite_data::SoundEvent);

    fn level_event(&mut self, event: i32, position: [i32; 3], data: i32);

    fn push_entities_up(&mut self, old: BlockState, new: BlockState, position: [i32; 3]);

    fn should_tick_blocks_at(&self, position: [i32; 3]) -> bool;
}

impl SculkLevel for Region<'_> {
    fn play_sound(&mut self, _position: [i32; 3], _event: calcite_data::SoundEvent) {}

    fn level_event(&mut self, _event: i32, _position: [i32; 3], _data: i32) {}

    fn push_entities_up(&mut self, _old: BlockState, _new: BlockState, _position: [i32; 3]) {}

    fn should_tick_blocks_at(&self, _position: [i32; 3]) -> bool {
        true
    }
}

#[derive(Clone, Copy)]
pub struct SculkConfig {
    pub world_generation: bool,
    pub replaceable: &'static BlockTag,
    pub growth_spawn_cost: i32,
    pub no_growth_radius: i32,
    pub charge_decay_rate: i32,
    pub additional_decay_rate: i32,
    pub can_place_shriekers: bool,
}

impl SculkConfig {
    pub fn level() -> SculkConfig {
        Self::level_with_shriekers(true)
    }

    pub fn level_with_shriekers(can_place_shriekers: bool) -> SculkConfig {
        SculkConfig {
            world_generation: false,
            replaceable: known().replaceable,
            growth_spawn_cost: 10,
            no_growth_radius: 4,
            charge_decay_rate: 10,
            additional_decay_rate: 5,
            can_place_shriekers,
        }
    }

    pub fn world_generation() -> SculkConfig {
        SculkConfig {
            world_generation: true,
            replaceable: known().replaceable_world_gen,
            growth_spawn_cost: 50,
            no_growth_radius: 1,
            charge_decay_rate: 5,
            additional_decay_rate: 10,
            can_place_shriekers: true,
        }
    }
}

struct Known {
    sculk: Block,
    vein: Block,
    water: Block,
    replaceable: &'static BlockTag,
    replaceable_world_gen: &'static BlockTag,
    inhibitors: &'static BlockTag,
    spread_sound: u32,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| Known {
        sculk: block("minecraft:sculk"),
        vein: block("minecraft:sculk_vein"),
        water: block("minecraft:water"),
        replaceable: tag("minecraft:sculk_replaceable"),
        replaceable_world_gen: tag("minecraft:sculk_replaceable_world_gen"),
        inhibitors: tag("minecraft:sculk_growth_inhibitors"),
        spread_sound: registry(SOUND_EVENTS)
            .and_then(|events| events.id_of(SPREAD_SOUND))
            .and_then(|id| u32::try_from(id).ok())
            .unwrap_or_else(|| panic!("{SPREAD_SOUND} is a vanilla sound")),
    })
}

fn vein_spreader(same_space: bool) -> Spreader {
    Spreader { block: known().vein, sculk: true, same_space }
}

#[derive(Clone, Copy, PartialEq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

impl Behaviour {
    fn of(state: BlockState) -> Behaviour {
        if state.block() == known().sculk {
            Behaviour::Sculk
        } else if state.block() == known().vein {
            Behaviour::Vein
        } else {
            Behaviour::Default
        }
    }

    fn can_change_state_on_spread(self) -> bool {
        self != Behaviour::Sculk
    }

    fn updated_decay_delay(self, delay: i32) -> i32 {
        match self {
            Behaviour::Default => (delay - 1).max(0),
            Behaviour::Sculk | Behaviour::Vein => 1,
        }
    }
}

fn available_faces(state: BlockState) -> u8 {
    if state.block() != known().vein {
        return 0;
    }
    Direction::ALL
        .iter()
        .enumerate()
        .filter(|(_, direction)| flag(state, direction.name()))
        .fold(0, |faces, (index, _)| faces | 1 << index)
}

pub fn place<L: SculkLevel>(def: &SculkPatchDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if !can_spread_from(region, origin) {
        return false;
    }
    let config = SculkConfig::world_generation();
    let mut spreader = SculkSpreader::default();
    for round in 0..def.spread_rounds + def.growth_rounds {
        for _ in 0..def.charge_count {
            spreader.add_cursors(origin, def.amount_per_charge);
        }
        let spread_veins = round < def.spread_rounds;
        for _ in 0..def.spread_attempts {
            spreader.update_cursors(region, random, origin, spread_veins, &config);
        }
        spreader.cursors.clear();
    }
    true
}

fn can_spread_from<L: FeatureLevel>(region: &L, origin: [i32; 3]) -> bool {
    let start = LevelReader::block(region, origin);
    if Behaviour::of(start) != Behaviour::Default {
        return true;
    }
    if !start.is_air() && !(start.block() == known().water && fluid(start).is_source()) {
        return false;
    }
    Direction::ALL.iter().any(|direction| {
        let position = direction.relative(origin);
        region.collision_shape_full_block(LevelReader::block(region, position), position)
    })
}
