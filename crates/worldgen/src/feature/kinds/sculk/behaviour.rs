use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::cursor::Cursor;
use super::{Behaviour, SculkConfig, SculkLevel, known, vein_spreader};
use crate::feature::blocks::{block, flag, offset, shuffle, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader, PosKind};
use crate::feature::survive::{can_attach_to, has_any_face};
use crate::feature::traits::{FluidKind, fluid};

const UPDATE_ALL: u32 = 3;
const MAX_GROWTH_RATE_RADIUS: i32 = 24;
const MAX_INHIBITORS: usize = 2;
const INHIBITOR_RANGE: i32 = 4;
const SHRIEKER_PLACEMENT_RATE: i32 = 11;

pub(super) fn spread_vein<L: SculkLevel>(
    level: &mut L,
    random: &mut L::Random,
    kind: Behaviour,
    position: [i32; 3],
    state: BlockState,
    facings: Option<u8>,
    config: &SculkConfig,
) -> bool {
    let post = config.world_generation.then_some(PosKind::Fixed);
    if kind == Behaviour::Default {
        match facings {
            None => {
                let here = LevelReader::block(level, position);
                return vein_spreader(true).spread_all(level, random, here, position, post) > 0;
            }
            Some(faces) if faces != 0 => {
                if !state.is_air() && !fluid(state).is_source_of(FluidKind::Water) {
                    return false;
                }
                return regrow(level, random, position, state, faces);
            }
            Some(_) => {}
        }
    }
    vein_spreader(false).spread_all(level, random, state, position, post) > 0
}

fn regrow<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], existing: BlockState, faces: u8) -> bool {
    let mut state = known().vein.default_state();
    let mut any = false;
    for (index, face) in Direction::ALL.iter().enumerate() {
        if faces & 1 << index != 0 && can_attach_to(&*level, *face, position) {
            state = with_flag(state, face.name(), true);
            any = true;
        }
    }
    if !any {
        return false;
    }
    if !fluid(existing).is_empty() {
        state = with_flag(state, "waterlogged", true);
    }
    level.set_block(random, position, state, UPDATE_ALL);
    true
}

pub(super) fn use_charge<L: SculkLevel>(
    level: &mut L,
    random: &mut L::Random,
    kind: Behaviour,
    cursor: &Cursor,
    origin: [i32; 3],
    spread_veins: bool,
    config: &SculkConfig,
) -> i32 {
    match kind {
        Behaviour::Default if cursor.decay_delay > 0 => cursor.charge,
        Behaviour::Default => 0,
        Behaviour::Vein => vein_charge(level, random, cursor, spread_veins, config),
        Behaviour::Sculk => sculk_charge(level, random, cursor, origin, config),
    }
}

fn vein_charge<L: SculkLevel>(level: &mut L, random: &mut L::Random, cursor: &Cursor, spread_veins: bool, config: &SculkConfig) -> i32 {
    if spread_veins && place_sculk(level, random, cursor.position, config) {
        cursor.charge - 1
    } else if random.next_int_bounded(config.charge_decay_rate) == 0 {
        calcite_java::mth::floor(f64::from(cursor.charge as f32 * 0.5))
    } else {
        cursor.charge
    }
}

fn sculk_charge<L: SculkLevel>(level: &mut L, random: &mut L::Random, cursor: &Cursor, origin: [i32; 3], config: &SculkConfig) -> i32 {
    let charge = cursor.charge;
    if charge == 0 || random.next_int_bounded(config.charge_decay_rate) != 0 {
        return charge;
    }
    let position = cursor.position;
    let close = dist_sqr(position, origin) < f64::from(config.no_growth_radius * config.no_growth_radius);
    if !close && can_place_growth(level, position) {
        if random.next_int_bounded(config.growth_spawn_cost) < charge {
            let growth = offset(position, 0, 1, 0);
            let state = growth_state(level, growth, random, config);
            level.set_block(random, growth, state, UPDATE_ALL);
            if let Some(sound) = state.sounds().place_sound {
                level.play_sound(position, sound);
            }
        }
        return 0.max(charge - config.growth_spawn_cost);
    }
    if random.next_int_bounded(config.additional_decay_rate) != 0 {
        charge
    } else if close {
        charge - 1
    } else {
        charge - decay_penalty(position, origin, charge, config)
    }
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> f64 {
    (0..3).map(|axis| f64::from(a[axis] - b[axis]).powi(2)).sum()
}

fn decay_penalty(position: [i32; 3], origin: [i32; 3], charge: i32, config: &SculkConfig) -> i32 {
    let radius = config.no_growth_radius;
    let outer = dist_sqr(position, origin).sqrt() as f32 - radius as f32;
    let max_reach = (MAX_GROWTH_RATE_RADIUS - radius) * (MAX_GROWTH_RATE_RADIUS - radius);
    let factor = 1.0f32.min(outer * outer / max_reach as f32);
    1.max((charge as f32 * factor * 0.5) as i32)
}

fn can_place_growth<L: LevelReader>(level: &L, position: [i32; 3]) -> bool {
    let above = level.block(offset(position, 0, 1, 0));
    if !above.is_air() && !(above.block() == known().water && fluid(above).is_source_of(FluidKind::Water)) {
        return false;
    }
    let mut found = 0;
    for x in -INHIBITOR_RANGE..=INHIBITOR_RANGE {
        for y in 0..=2 {
            for z in -INHIBITOR_RANGE..=INHIBITOR_RANGE {
                if known().inhibitors.contains(level.block(offset(position, x, y, z)).block()) {
                    found += 1;
                }
            }
        }
    }
    found <= MAX_INHIBITORS
}

fn growth_state<L: LevelReader>(level: &L, position: [i32; 3], random: &mut impl RandomSource, config: &SculkConfig) -> BlockState {
    let state = if config.can_place_shriekers && random.next_int_bounded(SHRIEKER_PLACEMENT_RATE) == 0 {
        with_flag(block("minecraft:sculk_shrieker").default_state(), "can_summon", config.world_generation)
    } else {
        block("minecraft:sculk_sensor").default_state()
    };
    if state.block().property("waterlogged").is_some() && !level.fluid(position).is_empty() {
        with_flag(state, "waterlogged", true)
    } else {
        state
    }
}

fn place_sculk<L: SculkLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], config: &SculkConfig) -> bool {
    let state = LevelReader::block(level, position);
    let mut supports = Direction::ALL;
    shuffle(&mut supports, random);
    for support in supports {
        if !flag(state, support.name()) {
            continue;
        }
        let support_position = support.relative(position);
        let support_state = LevelReader::block(level, support_position);
        if !config.replaceable.contains(support_state.block()) {
            continue;
        }
        let sculk = known().sculk.default_state();
        level.set_block(random, support_position, sculk, UPDATE_ALL);
        level.push_entities_up(support_state, sculk, support_position);
        level.play_sound(support_position, known().spread_sound.into());
        vein_spreader(false).spread_all(level, random, sculk, support_position, config.world_generation.then_some(PosKind::Fixed));
        let skip = support.opposite();
        for direction in Direction::ALL {
            if direction == skip {
                continue;
            }
            let vein_position = direction.relative(support_position);
            let vein = LevelReader::block(level, vein_position);
            if vein.block() == known().vein {
                discharge(level, random, Behaviour::Vein, vein, vein_position);
            }
        }
        return true;
    }
    false
}

pub(super) fn discharge<L: FeatureLevel>(level: &mut L, random: &mut L::Random, kind: Behaviour, mut state: BlockState, position: [i32; 3]) {
    if kind != Behaviour::Vein || state.block() != known().vein {
        return;
    }
    for direction in Direction::ALL {
        if flag(state, direction.name()) && LevelReader::block(level, direction.relative(position)).block() == known().sculk {
            state = with_flag(state, direction.name(), false);
        }
    }
    if !has_any_face(state) {
        state = if level.fluid(position).is_empty() { BlockState::AIR } else { known().water.default_state() };
    }
    level.set_block(random, position, state, UPDATE_ALL);
}
