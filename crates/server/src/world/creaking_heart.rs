use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::Level;
use super::block_entities::Data;
use super::blocks::{Pos, UPDATE_ALL, named};
use super::interaction::{Effect, Experience, block_center, is_true, value, with};

const CREAKING_HEART: &str = "minecraft:creaking_heart";
const STATE: &str = "creaking_heart_state";
const AXIS: &str = "axis";
const NATURAL: &str = "natural";
const UPROOTED: &str = "uprooted";
const AWAKE: &str = "awake";
const DORMANT: &str = "dormant";
const PALE_OAK_LOGS: &str = "minecraft:pale_oak_logs";
const CREAKING: &str = "creaking";
const EXPERIENCE: (i32, i32) = (20, 24);

static HEART: LazyLock<Block> = LazyLock::new(|| named(CREAKING_HEART));

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreakingHeart {
    pub creaking: Option<u128>,
    pub protector: Option<i32>,
    pub ticks_existed: i64,
    pub ticker: i32,
    pub emitter: i32,
    pub emitter_target: Option<[f64; 3]>,
    pub output_signal: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remover {
    Torn,
    Player(u128),
    Blast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectorRemoval {
    pub creaking: u128,
    pub protector: Option<i32>,
    pub by: Remover,
}

impl CreakingHeart {
    pub fn load(&self, tag: &Compound) -> CreakingHeart {
        let creaking = match tag.get(CREAKING) {
            Some(Tag::IntArray(parts)) if parts.len() == 4 => Some(parts.iter().fold(0u128, |uuid, part| uuid << 32 | u128::from(*part as u32))),
            _ => None,
        };
        let ticks_existed = if creaking.is_some() { 0 } else { self.ticks_existed };
        CreakingHeart { creaking, protector: None, ticks_existed, ..self.clone() }
    }

    pub fn save(&self, tag: &mut Compound) {
        if let Some(creaking) = self.creaking {
            let parts = [creaking >> 96, creaking >> 64, creaking >> 32, creaking].map(|part| part as u32 as i32);
            tag.insert(CREAKING.to_owned(), Tag::IntArray(parts.to_vec()));
        }
    }

    pub fn bind(&mut self, uuid: u128, protector: i32) {
        self.creaking = Some(uuid);
        self.protector = Some(protector);
    }

    pub fn unbind(&mut self) {
        self.protector = None;
        self.ticks_existed = 0;
    }

    pub fn clear(&mut self) {
        self.creaking = None;
        self.protector = None;
    }

    fn take(&mut self, by: Remover) -> Option<ProtectorRemoval> {
        let removal = ProtectorRemoval { creaking: self.creaking?, protector: self.protector, by };
        self.clear();
        Some(removal)
    }
}

pub fn is_creaking_heart(block: Block) -> bool {
    block == *HEART
}

pub fn is_awake(state: BlockState) -> bool {
    value(state, STATE) == Some(AWAKE)
}

pub fn is_uprooted(state: BlockState) -> bool {
    value(state, STATE) == Some(UPROOTED)
}

pub fn has_required_logs(level: &Level, state: BlockState, pos: Pos) -> bool {
    let axis = value(state, AXIS).unwrap_or_default();
    Direction::ALL
        .into_iter()
        .filter(|direction| ["x", "y", "z"][direction.axis()] == axis)
        .all(|direction| {
            let neighbour = level.block(direction.relative(pos));
            neighbour.is_in_tag(PALE_OAK_LOGS) && value(neighbour, AXIS).unwrap_or(axis) == axis
        })
}

impl Level {
    pub fn creaking_heart(&self, pos: Pos) -> Option<&CreakingHeart> {
        match &self.block_entity(pos)?.data {
            Data::CreakingHeart(heart) => Some(heart),
            _ => None,
        }
    }

    pub fn creaking_heart_mut(&mut self, pos: Pos) -> Option<&mut CreakingHeart> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::CreakingHeart(heart) => Some(heart),
            _ => None,
        }
    }

    pub fn creaking_heart_protects(&self, pos: Pos, uuid: u128) -> bool {
        self.creaking_heart(pos).is_some_and(|heart| heart.creaking == Some(uuid))
    }

    pub fn creaking_heart_output(&self, state: BlockState, pos: Pos) -> i32 {
        if is_uprooted(state) {
            return 0;
        }
        self.creaking_heart(pos).map_or(0, |heart| heart.output_signal)
    }

    fn creaking_heart_wakefulness(&self, state: BlockState, pos: Pos) -> BlockState {
        with(state, STATE, if self.block_flag(calcite_data::env_ids::CREAKING_ACTIVE, pos) { AWAKE } else { DORMANT })
    }

    pub fn creaking_heart_state(&self, state: BlockState, pos: Pos) -> BlockState {
        if has_required_logs(self, state, pos) && is_uprooted(state) { self.creaking_heart_wakefulness(state, pos) } else { state }
    }

    pub fn updated_creaking_heart_state(&self, state: BlockState, pos: Pos, unresolved: bool) -> BlockState {
        if !has_required_logs(self, state, pos) && unresolved {
            return with(state, STATE, UPROOTED);
        }
        self.creaking_heart_wakefulness(state, pos)
    }

    pub(in crate::world) fn creaking_heart_tick(&mut self, state: BlockState, pos: Pos) {
        let updated = self.creaking_heart_state(state, pos);
        if updated != state {
            self.set_block(pos, updated, UPDATE_ALL);
        }
    }

    fn remove_creaking_protector(&mut self, pos: Pos, by: Remover) {
        if let Some(removal) = self.creaking_heart_mut(pos).and_then(|heart| heart.take(by)) {
            self.queue_effect(Effect::Protector(removal));
        }
    }

    pub(in crate::world) fn creaking_heart_pre_remove(&mut self, pos: Pos) {
        self.remove_creaking_protector(pos, Remover::Torn);
    }

    pub fn creaking_heart_will_destroy(&mut self, state: BlockState, pos: Pos, player: Option<u128>, prevents_drops: bool, block_drops: bool) {
        if let Some(player) = player {
            self.remove_creaking_protector(pos, Remover::Player(player));
        }
        if prevents_drops {
            return;
        }
        if let Some(count) = self.roll_creaking_heart_experience(state)
            && block_drops
        {
            self.queue_effect(Effect::Experience(Experience { position: block_center(pos), count, experience: 1.0 }));
        }
    }

    pub(in crate::world) fn creaking_heart_blasted(&mut self, state: BlockState, pos: Pos, player_gathers: bool) -> Option<i32> {
        self.remove_creaking_protector(pos, Remover::Blast);
        if player_gathers { self.roll_creaking_heart_experience(state) } else { None }
    }

    fn roll_creaking_heart_experience(&mut self, state: BlockState) -> Option<i32> {
        if !is_true(state, NATURAL) {
            return None;
        }
        let (min, max) = EXPERIENCE;
        Some(self.random.next_int_between_inclusive(min, max))
    }
}
