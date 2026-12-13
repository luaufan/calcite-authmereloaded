use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use calcite_data::{BlockReplacement, BlockState, GameEvent};
use calcite_java::json::parse_strict;
use calcite_physics::BlockEntityShape;
use calcite_registries::codecs::block_predicates::BLOCK_PREDICATE;
use calcite_registries::codecs::state_providers::BLOCK_STATE_PROVIDER;
use calcite_registries::decode_installed;
use calcite_registries::schema::Schema;
use calcite_registries::value::Value;
use calcite_worldgen::feature::LevelReader;
use calcite_worldgen::feature::defs::{PredicateDef, ProviderDef};
use calcite_worldgen::providers::Generation;
use calcite_worldgen::tables::features::{Providers, predicate};
use calcite_worldgen::{Biome, HeightmapKind};

use super::Game;
use super::entities::Member;
use crate::log;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::game_events::Context;

const CENTER: f64 = 0.5;

struct Replacement {
    predicate: Option<PredicateDef>,
    provider: ProviderDef,
}

type Known = HashMap<usize, Option<&'static Replacement>>;

static REPLACEMENTS: OnceLock<Mutex<Known>> = OnceLock::new();

fn value(schema: &'static Schema, json: &str) -> Option<Value> {
    let element = parse_strict(json).ok()?;
    let (value, error) = decode_installed(schema, &element);
    if let Some(message) = error {
        log::warn(&format!("An enchantment block replacement never applies: {message}"));
        return None;
    }
    value
}

fn decoded(replacement: &BlockReplacement) -> Option<Replacement> {
    let tested = match replacement.predicate {
        Some(json) => Some(predicate(&value(&BLOCK_PREDICATE, json)?)),
        None => None,
    };
    let provider = Providers::installed().provider(&value(&BLOCK_STATE_PROVIDER, replacement.block_state)?);
    Some(Replacement { predicate: tested, provider })
}

fn replacement_of(replacement: &'static BlockReplacement) -> Option<&'static Replacement> {
    let mut known = REPLACEMENTS.get_or_init(Mutex::default).lock().expect("decoding a replacement never panics");
    *known.entry(std::ptr::from_ref(replacement) as usize).or_insert_with(|| decoded(replacement).map(|decoded| &*Box::leak(Box::new(decoded))))
}

pub(in crate::game) struct Obstructed<'a> {
    pub level: &'a Level,
    pub obstacles: &'a [Aabb],
}

impl LevelReader for Obstructed<'_> {
    fn log_error(&mut self, message: String) {
        crate::log::error(&message);
    }

    fn is_server_level(&self) -> bool {
        true
    }

    fn block_entity_shape(&self, pos: Pos) -> Option<BlockEntityShape> {
        LevelReader::block_entity_shape(self.level, pos)
    }

    fn block(&self, pos: Pos) -> BlockState {
        LevelReader::block(self.level, pos)
    }

    fn min_y(&self) -> i32 {
        LevelReader::min_y(self.level)
    }

    fn max_y(&self) -> i32 {
        LevelReader::max_y(self.level)
    }

    fn raw_brightness(&self, pos: Pos) -> i32 {
        LevelReader::raw_brightness(self.level, pos)
    }

    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        LevelReader::height(self.level, kind, x, z)
    }

    fn biome(&self, pos: Pos) -> Biome {
        LevelReader::biome(self.level, pos)
    }

    fn generation(&self) -> Generation {
        LevelReader::generation(self.level)
    }

    fn seed(&self) -> i64 {
        LevelReader::seed(self.level)
    }

    fn gen_depth(&self) -> i32 {
        LevelReader::gen_depth(self.level)
    }

    fn block_light(&self, pos: Pos) -> i32 {
        LevelReader::block_light(self.level, pos)
    }

    fn unobstructed(&self, pos: Pos) -> bool {
        let cell = Aabb::of_block(pos);
        !self.obstacles.iter().any(|obstacle| obstacle.intersects(&cell))
    }
}

fn bounds(positions: &[Pos]) -> Option<Aabb> {
    let first = *positions.first()?;
    let (low, high) = positions.iter().fold((first, first), |(low, high), pos| {
        (std::array::from_fn(|axis| low[axis].min(pos[axis])), std::array::from_fn(|axis| high[axis].max(pos[axis])))
    });
    Some(Aabb::new(low.map(f64::from), high.map(|axis| f64::from(axis) + 1.0)))
}

impl Game {
    pub(super) fn replace_blocks(&mut self, level: usize, member: Member, replacement: &'static BlockReplacement, positions: &[Pos]) {
        let (Some(decoded), Some(source)) = (replacement_of(replacement), self.vibration_source_of(level, member)) else {
            return;
        };
        let Some(mut random) = self.member_random(level, member).map(|random| random.clone()) else {
            return;
        };
        let obstacles = bounds(positions).map_or(Vec::new(), |area| self.building_blockers(level, &area));
        for &pos in positions {
            let world = &mut self.shared.world.levels[level];
            let mut reader = Obstructed { level: world, obstacles: &obstacles };
            if decoded.predicate.as_ref().is_some_and(|test| !test.test(&reader, pos)) {
                continue;
            }
            let state = decoded.provider.state(&mut reader, &mut random, pos);
            if world.set_block(pos, state, UPDATE_ALL)
                && let Some(event) = replacement.game_event
            {
                world.game_event(GameEvent::named(event), pos.map(|axis| f64::from(axis) + CENTER), Context::of(Some(source), None));
            }
        }
        if let Some(own) = self.member_random(level, member) {
            *own = random;
        }
        self.send_level_events(level);
    }
}
