use calcite_data::entity_data_ids::{CREAKING_CAN_MOVE, CREAKING_HOME_POS, CREAKING_IS_ACTIVE, CREAKING_IS_TEARING_DOWN};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::{EntityValue, pack_position, unpack_block_position};

use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState, state};
use super::Hostile;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::play::body::StepSound;

pub const CREAKING: &str = "minecraft:creaking";
pub const ATTACK_ANIMATION_TICKS: i32 = 15;
pub const INVULNERABILITY_TICKS: i32 = 8;
pub const TWITCH_DEATH_TICKS: i32 = 45;
pub const MAX_PLAYER_STUCK_COUNTER: i32 = 4;
const HOME_POS: &str = "home_pos";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const DAMAGING_MALUS: f32 = 8.0;
const POWDER_SNOW_MALUS: f32 = 8.0;
const LAVA_MALUS: f32 = 8.0;
const FREE_MALUS: f32 = 0.0;

#[derive(Default)]
pub struct Creaking {
    pub attack_ticks: i32,
    pub invulnerable_ticks: i32,
    pub stuck_counter: i32,
}

impl Creaking {
    pub fn voice(&self, data: &SynchedData, voice: Voice) -> Option<u32> {
        let name = match voice {
            Voice::Ambient if active(data) => return None,
            Voice::Ambient => "minecraft:entity.creaking.ambient",
            Voice::Hurt if home(data).is_some() => "minecraft:entity.creaking.sway",
            Voice::Hurt => "minecraft:entity.hostile.hurt",
            Voice::Death => "minecraft:entity.creaking.death",
            Voice::Eat | Voice::Step => return None,
        };
        Some(sound_id(name))
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(home) = home(data) {
            put(HOME_POS, Tag::IntArray(home.to_vec()));
        }
    }
}

pub fn is_creaking(entity: &Entity) -> bool {
    matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Hostile(Hostile::Creaking(_))))
}

pub fn creaking_of_mut(mob: &mut MobState) -> Option<&mut Creaking> {
    match &mut mob.kind {
        MobKind::Hostile(Hostile::Creaking(creaking)) => Some(creaking),
        _ => None,
    }
}

pub fn home(data: &SynchedData) -> Option<[i32; 3]> {
    match data.get(CREAKING_HOME_POS) {
        EntityValue::PresentBlockPos(_, packed) => Some(unpack_block_position(*packed)),
        _ => None,
    }
}

pub fn can_move(data: &SynchedData) -> bool {
    data.boolean(CREAKING_CAN_MOVE)
}

pub fn active(data: &SynchedData) -> bool {
    data.boolean(CREAKING_IS_ACTIVE)
}

pub fn tearing_down(data: &SynchedData) -> bool {
    data.boolean(CREAKING_IS_TEARING_DOWN)
}

pub fn set_tearing_down(data: &mut SynchedData) {
    data.set(CREAKING_IS_TEARING_DOWN, EntityValue::Bool(true));
}

pub fn set_transient(mob: &mut MobState, data: &mut SynchedData, pos: [i32; 3]) {
    let serializer = i32::from(calcite_data::data_serializers::OPTIONAL_BLOCK_POS);
    data.set(CREAKING_HOME_POS, EntityValue::PresentBlockPos(serializer, pack_position(pos)));
    let malus = &mut mob.navigation.malus;
    malus.set(PathType::Damaging, DAMAGING_MALUS);
    malus.set(PathType::PowderSnow, POWDER_SNOW_MALUS);
    malus.set(PathType::Lava, LAVA_MALUS);
    malus.set(PathType::Fire, FREE_MALUS);
    malus.set(PathType::FireInNeighbor, FREE_MALUS);
}

pub fn load_home(mob: &mut MobState, tag: &Compound, data: &mut SynchedData) {
    if !matches!(mob.kind, MobKind::Hostile(Hostile::Creaking(_))) {
        return;
    }
    if let Some(&[x, y, z]) = tag.int_array(HOME_POS) {
        set_transient(mob, data, [x, y, z]);
    }
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id("minecraft:entity.creaking.step").into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}

pub fn walk_target_value(_: &dyn crate::game::spawning::SpawnView, _: [i32; 3]) -> f32 {
    0.0
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Creaking, &mob.living);
    mob.navigation.path.set_can_float(true);
}
