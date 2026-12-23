#[cfg(test)]
mod attribute_parity;
mod climate;
#[cfg(test)]
mod parity;
mod plans;
mod precipitation;

use std::sync::LazyLock;

use calcite_data::game_rule_ids::{MAX_SNOW_ACCUMULATION_HEIGHT, RANDOM_TICK_SPEED, SPAWN_MOBS, SPAWN_MONSTERS, SPREAD_VINES};
use calcite_data::{Block, BlockState, RandomTickRule};
use calcite_random::RandomSource;
use calcite_world::{GameRules, cell_of};

use super::blocks::Pos;

pub use climate::Precipitation;
pub use plans::TickPlans;
use plans::Plan;
use super::{Level, Slot};

const POSITION_MULTIPLIER: i32 = 3;
const POSITION_INCREMENT: i32 = 1_013_904_223;
const PRECIPITATION_CHANCE: i32 = 48;
const SECTION_MASK: i32 = 15;

struct Known {
    ice: BlockState,
    snow: BlockState,
    water_cauldron: BlockState,
    powder_snow_cauldron: BlockState,
}

fn known() -> &'static Known {
    static KNOWN: LazyLock<Known> = LazyLock::new(|| {
        let state = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is a vanilla block")).default_state();
        Known {
            ice: state("minecraft:ice"),
            snow: state("minecraft:snow"),
            water_cauldron: state("minecraft:water_cauldron"),
            powder_snow_cauldron: state("minecraft:powder_snow_cauldron"),
        }
    });
    &KNOWN
}

fn advance(rand_value: &mut i32) -> [i32; 3] {
    *rand_value = rand_value.wrapping_mul(POSITION_MULTIPLIER).wrapping_add(POSITION_INCREMENT);
    let value = *rand_value >> 2;
    [value & SECTION_MASK, value >> 16 & SECTION_MASK, value >> 8 & SECTION_MASK]
}

struct SectionWalk {
    index: usize,
    remaining: Option<i32>,
    sections: usize,
    min_section: i32,
    min_x: i32,
    min_z: i32,
}

impl SectionWalk {
    fn next_ticking(&mut self, chunk: &calcite_world::Chunk, rand_value: &mut i32, speed: i32) -> Option<(BlockState, Pos)> {
        while self.index < self.sections {
            let Some(section) = chunk.sections.get(self.index) else {
                self.index += 1;
                continue;
            };
            let remaining = match &mut self.remaining {
                Some(remaining) => remaining,
                None => {
                    if !section.is_randomly_ticking() {
                        self.index += 1;
                        continue;
                    }
                    self.remaining.insert(speed)
                }
            };
            let y = (self.min_section + self.index as i32) << 4;
            while *remaining > 0 {
                *remaining -= 1;
                let [dx, dy, dz] = advance(rand_value);
                if let Some(state) = section.randomly_ticking_block(((dy as usize) << 8) | ((dz as usize) << 4) | (dx as usize)) {
                    return Some((state, [self.min_x + dx, y + dy, self.min_z + dz]));
                }
            }
            self.remaining = None;
            self.index += 1;
        }
        None
    }
}

pub struct ChunkTickRules {
    pub speed: i32,
    pub max_snow_height: i32,
    pub spread_vines: bool,
    pub spawning_monsters: bool,
}

impl ChunkTickRules {
    pub fn read(rules: &GameRules) -> ChunkTickRules {
        ChunkTickRules {
            speed: rules.int(RANDOM_TICK_SPEED),
            max_snow_height: rules.int(MAX_SNOW_ACCUMULATION_HEIGHT),
            spread_vines: rules.boolean(SPREAD_VINES),
            spawning_monsters: rules.boolean(SPAWN_MOBS) && rules.boolean(SPAWN_MONSTERS),
        }
    }
}

impl Level {
    #[cfg(test)]
    pub fn tick_chunk(&mut self, chunk: (i32, i32), rules: &ChunkTickRules) {
        self.tick_planned_chunk(&mut Plan::unread(chunk), rules);
    }

    fn tick_planned_chunk(&mut self, plan: &mut Plan, rules: &ChunkTickRules) {
        let (chunk_x, chunk_z) = plan.pos;
        let (min_x, min_z) = (chunk_x << 4, chunk_z << 4);
        for _ in 0..rules.speed {
            if self.random.next_int_bounded(PRECIPITATION_CHANCE) == 0 {
                let pos = self.block_random_pos([min_x, 0, min_z]);
                self.tick_precipitation(pos, rules);
            }
        }
        if rules.speed <= 0 {
            return;
        }
        let mut walk = SectionWalk { index: 0, remaining: None, sections: self.dimension_type.section_count(), min_section: self.min_y() >> 4, min_x, min_z };
        if self.refresh_plan(plan) {
            let Some((index, remaining)) = self.follow_plan(plan, rules, walk.min_section) else {
                return;
            };
            walk.index = index;
            walk.remaining = Some(remaining);
        }
        while let Some(Slot { chunk, .. }) = self.chunks.get(&(chunk_x, chunk_z)) {
            let Some((state, pos)) = walk.next_ticking(chunk, &mut self.rand_value, rules.speed) else {
                return;
            };
            self.random_tick(state, pos, rules);
        }
    }

    fn follow_plan(&mut self, plan: &Plan, rules: &ChunkTickRules, min_section: i32) -> Option<(usize, i32)> {
        let (min_x, min_z) = (plan.pos.0 << 4, plan.pos.1 << 4);
        for (index, cells) in plan.sections() {
            let mut remaining = rules.speed;
            while remaining > 0 {
                remaining -= 1;
                let [dx, dy, dz] = advance(&mut self.rand_value);
                let at = ((dy as usize) << 8) | ((dz as usize) << 4) | (dx as usize);
                if cells >> cell_of(at) & 1 == 0 {
                    continue;
                }
                let Slot { chunk, .. } = self.chunks.get(&plan.pos)?;
                let Some(state) = chunk.sections.get(index).and_then(|section| section.randomly_ticking_block(at)) else {
                    continue;
                };
                self.random_tick(state, [min_x + dx, ((min_section + index as i32) << 4) + dy, min_z + dz], rules);
                if !self.plan_holds(plan) {
                    return Some((index, remaining));
                }
            }
        }
        None
    }

    pub fn block_random_pos(&mut self, [x, y, z]: Pos) -> Pos {
        let [dx, dy, dz] = advance(&mut self.rand_value);
        [x + dx, y + dy, z + dz]
    }

    fn random_tick(&mut self, state: BlockState, pos: Pos, rules: &ChunkTickRules) {
        match state.block().random_tick_rule() {
            RandomTickRule::Crop => self.crop_random_tick(state, pos, false),
            RandomTickRule::GatedCrop => self.crop_random_tick(state, pos, true),
            RandomTickRule::NetherWart => self.nether_wart_random_tick(state, pos),
            RandomTickRule::Cocoa => self.cocoa_random_tick(state, pos),
            RandomTickRule::SweetBerryBush => self.sweet_berry_random_tick(state, pos),
            RandomTickRule::Stem => self.stem_random_tick(state, pos),
            RandomTickRule::SugarCane => self.sugar_cane_random_tick(state, pos),
            RandomTickRule::Cactus => self.cactus_random_tick(state, pos),
            RandomTickRule::Bamboo => self.bamboo_random_tick(state, pos),
            RandomTickRule::BambooSapling => self.bamboo_sapling_random_tick(pos),
            RandomTickRule::PitcherCrop => self.pitcher_random_tick(state, pos),
            RandomTickRule::Sapling => self.sapling_random_tick(state, pos),
            RandomTickRule::Propagule => self.propagule_random_tick(state, pos),
            RandomTickRule::Leaves => self.leaves_random_tick(state, pos),
            RandomTickRule::Mushroom => self.mushroom_random_tick(state, pos),
            RandomTickRule::Nylium => self.nylium_random_tick(state, pos),
            RandomTickRule::Liquid => {
                self.lava_random_tick(pos);
                self.lava_random_tick(pos);
            }
            RandomTickRule::GrowingPlant => self.growing_plant_random_tick(state, pos),
            RandomTickRule::Vine => self.vine_random_tick(state, pos, rules.spread_vines),
            RandomTickRule::Spreading => self.spreading_random_tick(state, pos),
            RandomTickRule::Farmland => self.farmland_random_tick(state, pos),
            RandomTickRule::SnowLayer => self.snow_layer_random_tick(pos),
            RandomTickRule::Ice => self.ice_random_tick(state, pos),
            RandomTickRule::Weathering => self.weathering_random_tick(state, pos),
            RandomTickRule::WeatheringChest => self.weathering_chest_random_tick(state, pos),
            RandomTickRule::Speleothem => self.speleothem_random_tick(state, pos),
            RandomTickRule::PointedDripstone => self.pointed_dripstone_random_tick(state, pos),
            RandomTickRule::Icicle => self.icicle_random_tick(state, pos),
            RandomTickRule::RedstoneOre => self.redstone_ore_random_tick(state, pos),
            RandomTickRule::BuddingAmethyst => self.budding_amethyst_random_tick(pos),
            RandomTickRule::ChorusFlower => self.chorus_flower_random_tick(state, pos),
            RandomTickRule::Eyeblossom => self.eyeblossom_random_tick(state, pos),
            RandomTickRule::FlowerPot => self.potted_eyeblossom_random_tick(state, pos),
            RandomTickRule::TurtleEgg => self.turtle_egg_random_tick(state, pos),
            RandomTickRule::DriedGhast => self.dried_ghast_random_tick(state, pos),
            RandomTickRule::NetherPortal => self.nether_portal_random_tick(pos, rules.spawning_monsters),
            RandomTickRule::None => {}
        }
    }
}
