use calcite_ai::brain::keys::{DIG_COOLDOWN, IS_EMERGING};
use calcite_ai::brain::mobs::warden::{DIGGING, DIGGING_COOLDOWN, EMERGE_DURATION, EMERGING, ROARING};
use calcite_data::damage_tags::BYPASSES_INVULNERABILITY;
use calcite_data::entity_data_ids::WARDEN_CLIENT_ANGER_LEVEL;
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;

use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState, mob_mut, state};
use super::Hostile;
use super::super::living::no_ai;
use super::warden_anger::{AngerLevel, AngerManagement};
use super::warden_view::WardenAct;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;
use crate::world::game_events::Vibrations;

pub const WARDEN: &str = "minecraft:warden";
pub const EXPERIENCE: i32 = 5;
pub const VIBRATION_RADIUS: i32 = 16;
pub const SOUND_VOLUME: f32 = 4.0;
pub const STRIDE: f32 = 0.55;
pub const BLOCKING_DISABLE_SECONDS: f32 = 5.0;
pub const AGITATED_SOUND: &str = "minecraft:entity.warden.agitated";
pub const AGITATED_VOLUME: f32 = 5.0;
const HIDDEN_HEIGHT: f32 = 1.0;
const DEFAULT_EYE_FRACTION: f32 = 0.85;
const STEP_VOLUME: f32 = 10.0;
const STEP_PITCH: f32 = 1.0;
const ANGER: &str = "anger";
const LISTENER: &str = "listener";
const DAMAGING_MALUS: f32 = 8.0;
const POWDER_SNOW_MALUS: f32 = 8.0;
const LAVA_MALUS: f32 = 8.0;
const FREE_MALUS: f32 = 0.0;

#[derive(Default)]
pub struct Warden {
    pub anger: AngerManagement,
    pub vibrations: Vibrations,
}

impl Warden {
    pub fn voice(&self, data: &SynchedData, voice: Voice, attack_target: Option<i32>) -> Option<u32> {
        let name = match voice {
            Voice::Hurt => "minecraft:entity.warden.hurt",
            Voice::Death => "minecraft:entity.warden.death",
            Voice::Step => "minecraft:entity.warden.step",
            Voice::Ambient if data.pose() == ROARING || hidden_pose(data.pose()) => return None,
            Voice::Ambient => AngerLevel::of(self.anger.active_anger(attack_target)).ambient_sound(),
            Voice::Eat => return None,
        };
        Some(sound_id(name))
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(ANGER, self.anger.save());
        put(LISTENER, self.vibrations.save());
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.anger = AngerManagement::load(tag.get(ANGER));
        data.set(WARDEN_CLIENT_ANGER_LEVEL, EntityValue::Int(self.anger.active_anger(None)));
        self.vibrations = Vibrations::load(tag.get(LISTENER));
    }
}

pub fn hidden_pose(pose: i32) -> bool {
    pose == DIGGING || pose == EMERGING
}

pub fn is_warden(entity: &Entity) -> bool {
    matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Hostile(Hostile::Warden(_))))
}

pub fn hidden(entity: &Entity) -> bool {
    is_warden(entity) && hidden_pose(entity.data.pose())
}

pub fn shielded_from(entity: &Entity, source: &DamageSource) -> bool {
    hidden(entity) && !source.is(BYPASSES_INVULNERABILITY)
}

pub fn struck(entity: &Entity, source: &DamageSource) -> Option<Effect> {
    if !is_warden(entity) || no_ai(&entity.data) || hidden_pose(entity.data.pose()) {
        return None;
    }
    let attacker = source.causing.as_ref();
    let living = attacker.is_some_and(|attacker| attacker.living());
    Some(Effect::Warden(WardenAct::Struck { attacker: attacker.map(|attacker| attacker.entity_id), living, direct: source.is_direct() }))
}

pub fn emerging(entity: &Entity) -> bool {
    is_warden(entity) && entity.data.pose() == EMERGING
}

pub fn dimensions(adult: Dimensions, data: &SynchedData) -> Dimensions {
    posed(adult, data.pose())
}

pub fn posed(adult: Dimensions, pose: i32) -> Dimensions {
    if hidden_pose(pose) { Dimensions { width: adult.width, height: HIDDEN_HEIGHT, eye_height: HIDDEN_HEIGHT * DEFAULT_EYE_FRACTION } } else { adult }
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id("minecraft:entity.warden.step").into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}

pub fn walk_target_value(_: &dyn crate::game::spawning::SpawnView, _: [i32; 3]) -> f32 {
    0.0
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Warden, &mob.living);
    mob.navigation.path.set_can_float(true);
    mob.navigation.malus.set(PathType::UnpassableRail, FREE_MALUS);
    mob.navigation.malus.set(PathType::Damaging, DAMAGING_MALUS);
    mob.navigation.malus.set(PathType::PowderSnow, POWDER_SNOW_MALUS);
    mob.navigation.malus.set(PathType::Lava, LAVA_MALUS);
    mob.navigation.malus.set(PathType::Fire, FREE_MALUS);
    mob.navigation.malus.set(PathType::FireInNeighbor, FREE_MALUS);
}

pub fn finalize(entity: &mut Entity, triggered: bool) {
    if !is_warden(entity) {
        return;
    }
    if triggered {
        entity.data.set_pose(EMERGING);
    }
    let Some(thinker) = mob_mut(&mut entity.behavior).thinker.as_deref_mut() else {
        return;
    };
    thinker.mind.memories.set_with_expiry(DIG_COOLDOWN, (), DIGGING_COOLDOWN);
    if triggered {
        thinker.mind.memories.set_with_expiry(IS_EMERGING, (), i64::from(EMERGE_DURATION));
    }
}
