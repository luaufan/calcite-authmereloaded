use calcite_ai::Home;
use calcite_data::game_rule_ids::SPAWN_WANDERING_TRADERS;
use calcite_data::{entity_type_id, poi_types};
use calcite_physics::block_collision_shape;
use calcite_random::{LegacyRandom, RandomSource, unique_seed};
use calcite_world::{HeightmapKind, Occupancy, TraderData, WANDERING_TRADER_FILE};

use super::placement::is_spawn_position_ok;
use super::rules::in_biome_tag;
use super::tuning::tuning;
use crate::game::Game;
use crate::log::SERVER_THREAD;
use crate::world::saved_reads::load_saved;
use crate::game::entities::mob::{self, wandering_trader::{WANDERING_TRADER, trader_of_mut}};
use crate::game::saving::SAVED_DATA_FOLDER;
use crate::world::Level;

const SEEDED_SPAWNER_SEED: i64 = 10;

pub struct TraderSpawner {
    pub delay: i32,
    pub data: Option<TraderData>,
    random: LegacyRandom,
}

impl TraderSpawner {
    pub fn new() -> TraderSpawner {
        let mut random = LegacyRandom::new(unique_seed());
        calcite_random::seed_fixed(&mut random, SEEDED_SPAWNER_SEED);
        TraderSpawner { delay: tuning().custom.trader_tick_delay, data: None, random }
    }
}

fn heightmap(kind: usize) -> HeightmapKind {
    let name = calcite_data::spawn_type(kind).heightmap;
    HeightmapKind::ALL.into_iter().find(|each| each.key() == name).expect("spawn heightmaps are vanilla heightmaps")
}

fn spawn_position_near(level: &Level, random: &mut LegacyRandom, (kind, reference): (usize, [i32; 3]), radius: i32) -> Option<[i32; 3]> {
    for _ in 0..tuning().custom.trader_position_attempts {
        let x = reference[0] + random.next_int_bounded(radius * 2) - radius;
        let z = reference[2] + random.next_int_bounded(radius * 2) - radius;
        let spot = [x, level.height(heightmap(kind), x, z), z];
        if is_spawn_position_ok(level, kind, spot) {
            return Some(spot);
        }
    }
    None
}

fn has_enough_space(level: &Level, [x, y, z]: [i32; 3]) -> bool {
    let [width, height] = [tuning().custom.trader_space_width, tuning().custom.trader_space_height];
    (y..=y + height).all(|y| (z..=z + width).all(|z| (x..=x + width).all(|x| block_collision_shape(level.block([x, y, z]), level, [x, y, z]).is_empty())))
}

fn meeting_point(level: &Level, center: [i32; 3], radius: i32) -> Option<[i32; 3]> {
    let meeting = poi_types().iter().position(|kind| kind.name == tuning().custom.trader_meeting_poi)?;
    level.poi.borrow_mut().in_range(&|kind: u16| usize::from(kind) == meeting, center, radius, Occupancy::Any).first().map(|record| record.pos)
}

impl Game {
    pub(super) fn tick_trader(&mut self, level: usize) {
        if !self.shared.world.rules.boolean(SPAWN_WANDERING_TRADERS) {
            return;
        }
        let custom = &tuning().custom;
        self.custom_spawners.trader.delay -= 1;
        if self.custom_spawners.trader.delay > 0 {
            return;
        }
        self.custom_spawners.trader.delay = custom.trader_tick_delay;
        let folder = self.shared.world.dir.join(SAVED_DATA_FOLDER);
        let data = self.trader_data(&folder);
        let delay = data.spawn_delay() - custom.trader_tick_delay;
        data.set_spawn_delay(delay);
        if delay > 0 {
            return;
        }
        data.set_spawn_delay(custom.trader_spawn_delay);
        let chance = data.spawn_chance();
        data.set_spawn_chance((chance + custom.trader_chance_step).clamp(custom.trader_min_chance, custom.trader_max_chance));
        if self.custom_spawners.trader.random.next_int_bounded(custom.trader_chance_roll) <= chance
            && self.spawn_wandering_trader(level)
            && let Some(data) = self.custom_spawners.trader.data.as_mut()
        {
            data.set_spawn_chance(custom.trader_min_chance);
        }
    }

    fn trader_data(&mut self, folder: &std::path::Path) -> &mut TraderData {
        let data = &mut self.custom_spawners.trader.data;
        data.get_or_insert_with(|| load_saved(SERVER_THREAD, folder, WANDERING_TRADER_FILE, TraderData::load))
    }

    fn spawn_wandering_trader(&mut self, level: usize) -> bool {
        let custom = &tuning().custom;
        let alive: Vec<[i32; 3]> = self.custom_watchers(level).into_iter().filter(|watcher| watcher.alive).map(|watcher| watcher.block).collect();
        if alive.is_empty() {
            return true;
        }
        let player = alive[self.shared.world.levels[level].random.next_int_bounded(alive.len() as i32) as usize];
        if self.custom_spawners.trader.random.next_int_bounded(custom.trader_spawn_one_in) != 0 {
            return false;
        }
        let Some(kind) = entity_type_id(WANDERING_TRADER) else {
            return false;
        };
        let at = &self.shared.world.levels[level];
        let reference = meeting_point(at, player, custom.trader_radius).unwrap_or(player);
        let random = &mut self.custom_spawners.trader.random;
        let Some(spot) = spawn_position_near(at, random, (kind, reference), custom.trader_radius).filter(|&spot| has_enough_space(at, spot)) else {
            return false;
        };
        if in_biome_tag(at, &custom.trader_excluded_biomes, spot) {
            return false;
        }
        let id = self.shared.next_entity_id();
        let Some(trader) = crate::game::spawn_eggs::create_at(kind, (spot, false, false), (&mut self.shared.world, level, id), mob::SpawnReason::Event) else {
            return false;
        };
        let block = trader.body.block_position();
        self.spawn_sounding(level, trader, None);
        for _ in 0..custom.trader_llamas {
            let random = &mut self.custom_spawners.trader.random;
            if let Some(llama_spot) = spawn_position_near(&self.shared.world.levels[level], random, (kind, block), custom.trader_llama_radius) {
                self.spawn_trader_llama(level, id, llama_spot);
            }
        }
        if let Some(entity) = self.entities[level].get_mut(id) {
            if let Some(trader) = trader_of_mut(entity) {
                trader.despawn_delay = custom.trader_despawn_delay;
                trader.wander_target = Some(reference);
            }
            if let Some(state) = mob::state_mut(entity) {
                state.home = Some(Home { center: reference, radius: custom.trader_home_radius });
            }
        }
        true
    }

    pub(in crate::game) fn save_trader_data(&mut self, folder: &std::path::Path) -> std::io::Result<()> {
        match self.custom_spawners.trader.data.as_mut() {
            Some(data) => data.save_if_dirty(folder),
            None => Ok(()),
        }
    }
}
