mod breath;
mod bucket;
mod fish;
mod fish_spawn;
mod fish_variants;
mod fish_view;
mod pufferfish;
mod dolphin;
mod dolphin_goals;
mod dolphin_view;
mod squid;
mod tadpole;
mod view;

use calcite_ai::{PlayerGlimpse, Surroundings};
use calcite_data::effect_ids::LEVITATION;
use calcite_nbt::{Compound, Tag};
use calcite_random::LegacyRandom;

use super::ageable::Ageable;
use super::voice::{Voice, sound_id};
use super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::entities::Entities;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Body, Physique, Place, StepSound};
use crate::physics::Dimensions;
pub use breath::handle_air_supply;
pub use dolphin::{Dolphin, MAX_AIR as DOLPHIN_MAX_AIR, MAX_HEAD_ROT as DOLPHIN_MAX_HEAD_ROT};
pub use dolphin_view::{Thrown, after_think, attack_sound, dolphin_interact, dolphin_pick_up, probe_treasure, tick_end};
pub use squid::Squid;
pub use bucket::{bucket_pickup, copy_from_bucket, load_bucket_data};
pub use fish::{Fish, FishKind, flop as fish_flop};
pub use fish_spawn::{add_follower, finalize_fish};
pub use pufferfish::{is_pufferfish, puff_state, scale as pufferfish_scale, tick_start};
pub use fish_variants::{implicit_components as fish_components, salmon_scale};
pub use tadpole::{after_brain as tadpole_after_brain, grown_on_load, grows_on_load, interact as tadpole_interact, make_brain as tadpole_brain};
pub use fish_view::{Schooling, fish_of, school, school_tick, schooled};

pub const AMBIENT_INTERVAL: i32 = 120;
const DOLPHIN_VOLUME: f32 = 1.0;
const NO_WALK_TARGET: f32 = 0.0;
const GENERIC_SWIM: &str = "minecraft:entity.generic.swim";

pub enum Aquatic {
    Squid(Squid),
    Dolphin(Dolphin),
    Fish(Fish),
}

pub struct Parts<'a> {
    pub id: i32,
    pub body: &'a mut Body,
    pub data: &'a mut SynchedData,
    pub random: &'a mut LegacyRandom,
}

impl Aquatic {
    pub fn create(name: &str) -> Option<Aquatic> {
        match name {
            squid::SQUID => Some(Aquatic::Squid(Squid::new(false))),
            squid::GLOW_SQUID => Some(Aquatic::Squid(Squid::new(true))),
            dolphin::DOLPHIN => Some(Aquatic::Dolphin(Dolphin::default())),
            _ => Fish::create(name).map(Aquatic::Fish),
        }
    }

    pub fn constructed(&mut self, random: &mut LegacyRandom) {
        match self {
            Aquatic::Squid(squid) => squid.constructed(random),
            Aquatic::Dolphin(_) | Aquatic::Fish(_) => {}
        }
    }

    pub fn ageable(&self) -> Option<&Ageable> {
        match self {
            Aquatic::Squid(squid) => Some(&squid.ageable),
            Aquatic::Dolphin(dolphin) => Some(&dolphin.ageable),
            Aquatic::Fish(_) => None,
        }
    }

    pub fn ageable_mut(&mut self) -> Option<&mut Ageable> {
        match self {
            Aquatic::Squid(squid) => Some(&mut squid.ageable),
            Aquatic::Dolphin(dolphin) => Some(&mut dolphin.ageable),
            Aquatic::Fish(_) => None,
        }
    }

    pub fn baby_dimensions(&self) -> Dimensions {
        match self {
            Aquatic::Squid(_) => squid::BABY_DIMENSIONS,
            Aquatic::Dolphin(_) | Aquatic::Fish(_) => dolphin::BABY_DIMENSIONS,
        }
    }

    pub fn sound_volume(&self) -> f32 {
        match self {
            Aquatic::Squid(_) => squid::SOUND_VOLUME,
            Aquatic::Dolphin(_) => DOLPHIN_VOLUME,
            Aquatic::Fish(_) => fish::SOUND_VOLUME,
        }
    }

    pub fn voice(&self, voice: Voice, in_water: bool) -> Option<u32> {
        match self {
            Aquatic::Squid(squid) => squid.voice(voice),
            Aquatic::Dolphin(_) => Dolphin::voice(voice, in_water),
            Aquatic::Fish(fish) => fish.voice(voice),
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Aquatic::Squid(squid) => squid.class_name(),
            Aquatic::Dolphin(_) => dolphin::CLASS_NAME,
            Aquatic::Fish(fish) => fish.class_name(),
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Aquatic::Squid(squid) => squid.save(data, put),
            Aquatic::Dolphin(_) => Dolphin::save(data, put),
            Aquatic::Fish(fish) => fish.save(data, put),
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        match self {
            Aquatic::Squid(squid) => squid.load(tag, data),
            Aquatic::Dolphin(_) => Dolphin::load(tag, data),
            Aquatic::Fish(fish) => fish.load(tag, data),
        }
    }

    pub fn default_gravity(&self) -> Option<f64> {
        match self {
            Aquatic::Squid(_) => Some(squid::GRAVITY),
            Aquatic::Dolphin(_) | Aquatic::Fish(_) => None,
        }
    }

    pub fn quiet_steps(&self) -> bool {
        match self {
            Aquatic::Squid(_) => true,
            Aquatic::Dolphin(_) | Aquatic::Fish(_) => false,
        }
    }

    pub fn breathes_air(&self) -> bool {
        matches!(self, Aquatic::Dolphin(_))
    }

    pub fn step_sound(&self) -> StepSound {
        match self {
            Aquatic::Fish(_) => StepSound::Silent,
            Aquatic::Squid(_) | Aquatic::Dolphin(_) => StepSound::Block,
        }
    }

    pub fn swim_sound(&self) -> u32 {
        match self {
            Aquatic::Fish(_) => fish::swim_sound(),
            Aquatic::Dolphin(_) => sound_id(dolphin::SWIM_SOUND),
            Aquatic::Squid(_) => sound_id(GENERIC_SWIM),
        }
    }

    pub fn splash_sound(&self) -> u32 {
        match self {
            Aquatic::Dolphin(_) => sound_id(dolphin::SPLASH_SOUND),
            Aquatic::Squid(_) | Aquatic::Fish(_) => sound_id(super::voice::GENERIC_SPLASH),
        }
    }

    pub fn dimensions(&self, adult: Dimensions, data: &SynchedData) -> Dimensions {
        match self {
            Aquatic::Fish(fish) => fish.dimensions(adult, data),
            Aquatic::Squid(_) | Aquatic::Dolphin(_) => adult,
        }
    }

    pub fn tadpole(&self) -> bool {
        matches!(self, Aquatic::Fish(fish) if fish.tadpole())
    }

    pub fn drops_experience(&self) -> bool {
        !self.tadpole()
    }
}

pub fn from_bucket(kind: &MobKind, data: &SynchedData) -> bool {
    matches!(kind, MobKind::Aquatic(Aquatic::Fish(fish)) if fish.counts_as_from_bucket(data))
}

pub fn is_tadpole(kind: &MobKind) -> bool {
    matches!(kind, MobKind::Aquatic(aquatic) if aquatic.tadpole())
}

pub fn walk_target_value(_level: &dyn crate::game::spawning::SpawnView, _block: [i32; 3]) -> f32 {
    NO_WALK_TARGET
}

pub fn lives_in_water(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(mob.kind, MobKind::Aquatic(_)))
}

pub fn breathes_air(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Aquatic(aquatic) if aquatic.breathes_air()))
}

pub fn pushed_by_fluid(entity: &Entity) -> bool {
    !lives_in_water(entity)
}

pub fn apply_fish_components(entity: &mut Entity, stack: &calcite_items::ItemStack) {
    let Entity { data, behavior, .. } = entity;
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Aquatic(Aquatic::Fish(fish)) = &mob.kind
    {
        fish_variants::apply_components(fish, data, stack);
    }
}

pub fn register_fish_goals(mob: &mut MobState, random: &mut LegacyRandom) {
    let MobKind::Aquatic(Aquatic::Fish(fish)) = &mob.kind else {
        return;
    };
    Fish::register_goals(fish.kind, fish.schooling(), mob, random);
}

pub fn register_goals(mob: &mut MobState) {
    let MobKind::Aquatic(aquatic) = &mob.kind else {
        return;
    };
    match aquatic {
        Aquatic::Squid(_) => squid::register_goals(mob),
        Aquatic::Dolphin(_) => dolphin_goals::register_goals(mob),
        Aquatic::Fish(_) => {}
    }
}

fn split(entity: &mut Entity) -> (Parts<'_>, &mut MobState) {
    let Entity { id, body, data, random, behavior, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        unreachable!("only mobs swim as water mobs");
    };
    (Parts { id: *id, body, data, random }, mob)
}

pub fn travel(entity: &mut Entity, around: (&Entities, &[PlayerGlimpse]), place: &Place, physique: &Physique, (input, speed): ([f32; 3], f32)) -> bool {
    let in_water = entity.in_water();
    let targeting = in_water && super::hostility::checked_target(entity, around, place.world.difficulty).is_some();
    let (parts, mob) = split(entity);
    match &mob.kind {
        MobKind::Aquatic(Aquatic::Squid(_)) => {
            let delta = parts.body.delta;
            parts.body.move_by(place, physique, delta);
            true
        }
        MobKind::Aquatic(Aquatic::Fish(_)) if in_water => {
            fish::travel_in_water(parts.body, place, physique, input, targeting);
            true
        }
        MobKind::Aquatic(Aquatic::Dolphin(_)) if in_water => {
            parts.body.move_relative(speed, input);
            let delta = parts.body.delta;
            parts.body.move_by(place, physique, delta);
            dolphin::after_water_move(parts.body, targeting);
            super::swimming::float_while_ridden(entity);
            true
        }
        _ => false,
    }
}

pub fn ai_step(entity: &mut Entity, store: &crate::game::entities::Entities, physique: &Physique, effects: &mut Vec<Effect>) {
    if super::state(entity).is_some_and(|mob| is_tadpole(&mob.kind)) {
        tadpole::ai_step(entity, effects);
        return;
    }
    pufferfish::touch_mobs(entity, store, effects);
    let in_water = entity.in_water();
    let (parts, mob) = split(entity);
    let levitation = mob.living.effects.amplifier(LEVITATION);
    let MobState { living, kind, .. } = mob;
    if let MobKind::Aquatic(Aquatic::Squid(squid)) = kind {
        let around = Surroundings {
            in_water,
            levitation,
            gravity: parts.body.gravity(physique),
            air_drag: physique.air_drag(),
        };
        squid.ai_step(parts, &around, &mut living.y_body_rot, effects);
    }
}

pub fn hurt(entity: &mut Entity, effects: &mut Vec<Effect>) -> bool {
    let (parts, mob) = split(entity);
    let voice = mob.voicing();
    match &mob.kind {
        MobKind::Aquatic(Aquatic::Squid(squid)) => squid.hurt(parts, &voice, mob.combat.hurt_by_mob.is_some(), mob.living.y_body_rot_o, effects),
        _ => true,
    }
}
