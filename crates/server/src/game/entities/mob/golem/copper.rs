use calcite_ai::brain::keys::TRANSPORT_ITEMS_COOLDOWN_TICKS;
use calcite_ai::brain::mobs::copper_golem::{GolemState, SPAWN_COOLDOWN};
use calcite_data::attribute_ids::FOLLOW_RANGE;
use calcite_data::data_serializers;
use calcite_data::entity_data_ids::{COPPER_GOLEM_COPPER_GOLEM_STATE, COPPER_GOLEM_DATA_WEATHER_STATE};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState, state, state_mut};
use super::Golem;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::play::body::StepSound;
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::containers::{ContainerUser, UserKind};
use crate::world::interaction::value;
use calcite_data::{BlockState, UseRule};
use calcite_items::ItemStack;
use calcite_worldgen::feature::shape::chest_connection;

pub const CONTAINER_RANGE: f64 = 3.0;
const CHEST_TYPE: &str = "type";
const SINGLE: &str = "single";

pub const COPPER_GOLEM: &str = "minecraft:copper_golem";
pub const WEATHER_STATES: [&str; 4] = ["unaffected", "exposed", "weathered", "oxidized"];
pub const IGNORE_WEATHERING: i64 = -2;
pub const UNSET_WEATHERING: i64 = -1;
pub const UNAFFECTED: usize = 0;
pub const OXIDIZED: usize = 3;
const REQUIRED_PATH_LENGTH: f32 = 48.0;
const FIRE_NEIGHBOR_MALUS: f32 = 16.0;
const FIRE_MALUS: f32 = -1.0;
const NEXT_WEATHER_KEY: &str = "next_weather_age";
const WEATHER_STATE_KEY: &str = "weather_state";

pub struct CopperGolem {
    pub next_weathering_tick: i64,
    pub opened_chest: Option<[i32; 3]>,
    pub last_lightning_bolt: Option<u128>,
}

impl Default for CopperGolem {
    fn default() -> CopperGolem {
        CopperGolem { next_weathering_tick: UNSET_WEATHERING, opened_chest: None, last_lightning_bolt: None }
    }
}

struct OxidationSounds {
    hurt: &'static str,
    death: &'static str,
    step: &'static str,
}

const FRESH_SOUNDS: OxidationSounds = OxidationSounds {
    hurt: "minecraft:entity.copper_golem.hurt",
    death: "minecraft:entity.copper_golem.death",
    step: "minecraft:entity.copper_golem.step",
};
const WEATHERED_SOUNDS: OxidationSounds = OxidationSounds {
    hurt: "minecraft:entity.copper_golem_weathered.hurt",
    death: "minecraft:entity.copper_golem_weathered.death",
    step: "minecraft:entity.copper_golem_weathered.step",
};
const OXIDIZED_SOUNDS: OxidationSounds = OxidationSounds {
    hurt: "minecraft:entity.copper_golem_oxidized.hurt",
    death: "minecraft:entity.copper_golem_oxidized.death",
    step: "minecraft:entity.copper_golem_oxidized.step",
};

fn oxidation_sounds(weather: usize) -> &'static OxidationSounds {
    match weather {
        0 | 1 => &FRESH_SOUNDS,
        2 => &WEATHERED_SOUNDS,
        _ => &OXIDIZED_SOUNDS,
    }
}

pub fn weather_state(data: &SynchedData) -> usize {
    match data.get(COPPER_GOLEM_DATA_WEATHER_STATE) {
        EntityValue::Id(_, id) => usize::try_from(*id).unwrap_or(UNAFFECTED).min(OXIDIZED),
        _ => UNAFFECTED,
    }
}

pub fn weather_value(weather: usize) -> EntityValue {
    EntityValue::Id(i32::from(data_serializers::WEATHERING_COPPER_STATE), weather as i32)
}

pub fn set_weather_state(data: &mut SynchedData, weather: usize) {
    data.set(COPPER_GOLEM_DATA_WEATHER_STATE, weather_value(weather));
}

pub fn force_weather_state(data: &mut SynchedData, weather: usize) {
    data.replace(COPPER_GOLEM_DATA_WEATHER_STATE, weather_value(weather));
}

pub fn state_value(golem_state: GolemState) -> (u8, EntityValue) {
    (COPPER_GOLEM_COPPER_GOLEM_STATE, EntityValue::Id(i32::from(data_serializers::COPPER_GOLEM_STATE), golem_state.id()))
}

pub fn set_golem_state(data: &mut SynchedData, golem_state: GolemState) {
    let (slot, value) = state_value(golem_state);
    data.set(slot, value);
}

pub fn next_weather(weather: usize) -> usize {
    (weather + 1).min(OXIDIZED)
}

pub fn previous_weather(weather: usize) -> usize {
    weather.saturating_sub(1)
}

pub fn copper_golem(entity: &Entity) -> Option<&CopperGolem> {
    match &state(entity)?.kind {
        MobKind::Golem(Golem::Copper(golem)) => Some(golem),
        _ => None,
    }
}

pub fn copper_golem_mut(entity: &mut Entity) -> Option<&mut CopperGolem> {
    match &mut state_mut(entity)?.kind {
        MobKind::Golem(Golem::Copper(golem)) => Some(golem),
        _ => None,
    }
}

pub enum CopperAct {
    Open(Vec<Pos>),
    Close(Pos),
    Transfer { writes: Vec<(Pos, usize, Option<ItemStack>)>, changed: Vec<Pos> },
    Weather,
}

pub fn connected_chest(state: BlockState, pos: Pos) -> Option<Pos> {
    let paired = state.block().use_rule() == UseRule::Chest && value(state, CHEST_TYPE).is_some_and(|kind| kind != SINGLE);
    chest_connection(state).filter(|_| paired).map(|direction| direction.relative(pos))
}

pub fn opened_positions(level: &Level, pos: Pos) -> Vec<Pos> {
    std::iter::once(pos).chain(connected_chest(level.block(pos), pos)).collect()
}

pub fn container_user(entity: &Entity, level: &Level) -> Option<ContainerUser> {
    let opened = copper_golem(entity)?.opened_chest?;
    Some(ContainerUser { kind: UserKind::Mob, bounds: entity.bounding_box(), range: CONTAINER_RANGE, opened: opened_positions(level, opened) })
}

pub fn constructed(mob: &mut MobState) {
    let follow_range = mob.living.attributes.value(FOLLOW_RANGE);
    mob.navigation.path.set_required_path_length_for(REQUIRED_PATH_LENGTH, follow_range);
    mob.navigation.path.set_can_open_doors(true);
    mob.persistence_required = true;
    mob.navigation.malus.set(PathType::FireInNeighbor, FIRE_NEIGHBOR_MALUS);
    mob.navigation.malus.set(PathType::DamagingInNeighbor, FIRE_NEIGHBOR_MALUS);
    mob.navigation.malus.set(PathType::Fire, FIRE_MALUS);
}

pub fn constructed_with_random(mob: &mut MobState, random: &mut LegacyRandom) {
    let (min, max) = SPAWN_COOLDOWN;
    let cooldown = random.next_int_in_range(min, max);
    if let Some(thinker) = mob.thinker.as_deref_mut() {
        thinker.mind.memories.set(TRANSPORT_ITEMS_COOLDOWN_TICKS, cooldown);
    }
}

impl CopperGolem {
    pub fn voice(data: &SynchedData, voice: Voice) -> Option<u32> {
        let sounds = oxidation_sounds(weather_state(data));
        match voice {
            Voice::Hurt => Some(sound_id(sounds.hurt)),
            Voice::Death => Some(sound_id(sounds.death)),
            _ => None,
        }
    }

    pub fn step_sound(data: &SynchedData) -> StepSound {
        StepSound::Fixed { sound: sound_id(oxidation_sounds(weather_state(data)).step).into(), volume: 1.0, pitch: 1.0 }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(NEXT_WEATHER_KEY, Tag::Long(self.next_weathering_tick));
        put(WEATHER_STATE_KEY, Tag::String(WEATHER_STATES[weather_state(data)].to_owned()));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.next_weathering_tick = tag.long(NEXT_WEATHER_KEY).unwrap_or(UNSET_WEATHERING);
        let weather = tag.string(WEATHER_STATE_KEY).and_then(|name| WEATHER_STATES.iter().position(|state| *state == name)).unwrap_or(UNAFFECTED);
        set_weather_state(data, weather);
    }
}
