use calcite_data::attribute_ids::{ATTACK_DAMAGE, ATTACK_KNOCKBACK};
use calcite_data::entity_data_ids::{HOGLIN_DATA_IMMUNE_TO_ZOMBIFICATION, ZOGLIN_DATA_BABY_ID};
use calcite_data::env_ids::PIGLINS_ZOMBIFY;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_ai::brain::vec::normalize;
use calcite_java::mth;
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::living::no_ai;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState, add_effect, mob_mut, state};
use calcite_ai::brain::MemoryKind;
use super::Nether;
use crate::game::play::EffectInstance;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use calcite_data::effect_ids::NAUSEA;
use crate::game::play::attributes::Attributes;
use crate::game::play::body::StepSound;
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;
use crate::world::Level;

pub const HOGLIN: &str = "minecraft:hoglin";
pub const ZOGLIN: &str = "minecraft:zoglin";
pub const HOGLIN_CLASS: &str = "Hoglin";
pub const ZOGLIN_CLASS: &str = "Zoglin";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.75, height: 0.85, eye_height: 0.625 };
pub const EXPERIENCE: i32 = 5;
pub const BABY_EXPERIENCE: i32 = 3;
pub const CONVERSION_TIME: i32 = 300;
pub const ATTACK_ANIMATION: i32 = 10;
pub const ATTACK_EVENT: u8 = 4;
pub const NAUSEA_TICKS: i32 = 200;
pub const BABY_CHANCE: f32 = 0.2;
const BABY_AGE: i32 = -24000;
const ADULT_ATTACK_DAMAGE: f64 = 6.0;
const BABY_ATTACK_DAMAGE: f64 = 0.5;
const FOOD: &str = "minecraft:hoglin_food";
const FAVORITE: &str = "minecraft:crimson_nylium";
const FAVORITE_VALUE: f32 = 10.0;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const THROW_ANGLE_SPREAD: i32 = 21;
const THROW_ANGLE_OFFSET: i32 = 10;
const THROW_SCALE: f32 = 0.5;
const THROW_MIN: f32 = 0.2;
const THROW_LIFT: f64 = 0.5;

#[derive(Default)]
pub struct Tusks {
    pub attack_animation: i32,
}

impl Tusks {
    pub fn ai_step(&mut self) {
        if self.attack_animation > 0 {
            self.attack_animation -= 1;
        }
    }
}

#[derive(Default)]
pub struct Hoglin {
    pub animal: Animal,
    pub tusks: Tusks,
    pub time_in_overworld: i32,
    pub cannot_be_hunted: bool,
    pub baby_damage: bool,
}

#[derive(Default)]
pub struct Zoglin {
    pub tusks: Tusks,
    pub baby: bool,
}

pub fn throw_power(entity: &Entity) -> Option<f64> {
    let adult = match super::nether(entity)? {
        Nether::Hoglin(hoglin) => hoglin.animal.ageable.age >= 0,
        Nether::Zoglin(zoglin) => !zoglin.baby,
        _ => false,
    };
    adult.then(|| state(entity).map_or(0.0, |mob| mob.living.attributes.value(ATTACK_KNOCKBACK)))
}

pub fn is_hoglin(entity: &Entity) -> bool {
    matches!(super::nether(entity), Some(Nether::Hoglin(_)))
}

pub fn pacified(mob: &MobState) -> bool {
    matches!(mob.kind, MobKind::Nether(Nether::Hoglin(_))) && mob.thinker.as_deref().is_some_and(|thinker| thinker.mind.memories.has(MemoryKind::Pacified))
}

pub fn immune_to_zombification(data: &SynchedData) -> bool {
    data.boolean(HOGLIN_DATA_IMMUNE_TO_ZOMBIFICATION)
}

pub fn converting(data: &SynchedData, level: &Level, position: [f64; 3]) -> bool {
    !immune_to_zombification(data) && !no_ai(data) && level.attribute_flag(PIGLINS_ZOMBIFY, position)
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn walk_target_value(level: &dyn SpawnView, [x, y, z]: [i32; 3]) -> f32 {
    if level.block([x, y - 1, z]).block().name() == FAVORITE { FAVORITE_VALUE } else { 0.0 }
}

fn attack_damage(baby: bool) -> f64 {
    if baby { BABY_ATTACK_DAMAGE } else { ADULT_ATTACK_DAMAGE }
}

impl Hoglin {
    pub fn experience(&self) -> i32 {
        if self.baby_damage { BABY_EXPERIENCE } else { EXPERIENCE }
    }

    pub fn follow_age(&mut self, attributes: &mut Attributes) {
        let baby = self.animal.ageable.age < 0;
        if baby != self.baby_damage {
            self.baby_damage = baby;
            attributes.set_base(ATTACK_DAMAGE, attack_damage(baby));
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("IsImmuneToZombification", Tag::Byte(i8::from(immune_to_zombification(data))));
        put("TimeInOverworld", Tag::Int(self.time_in_overworld));
        put("CannotBeHunted", Tag::Byte(i8::from(self.cannot_be_hunted)));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        data.set(HOGLIN_DATA_IMMUNE_TO_ZOMBIFICATION, EntityValue::Bool(tag.boolean("IsImmuneToZombification").unwrap_or(false)));
        self.time_in_overworld = tag.int("TimeInOverworld").unwrap_or(0);
        self.cannot_be_hunted = tag.boolean("CannotBeHunted").unwrap_or(false);
        self.follow_age(attributes);
    }
}

impl Zoglin {
    pub fn set_baby(&mut self, baby: bool, data: &mut SynchedData, attributes: &mut Attributes) {
        self.baby = baby;
        data.set(ZOGLIN_DATA_BABY_ID, EntityValue::Bool(baby));
        if baby {
            attributes.set_base(ATTACK_DAMAGE, BABY_ATTACK_DAMAGE);
        }
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put("IsBaby", Tag::Byte(i8::from(self.baby)));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        self.set_baby(tag.boolean("IsBaby").unwrap_or(false), data, attributes);
    }
}

pub fn finalize(entity: &mut Entity, random: &mut impl RandomSource) {
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let MobKind::Nether(nether) = &mut mob.kind else {
        return;
    };
    match nether {
        Nether::Hoglin(hoglin) if random.next_float() < BABY_CHANCE => hoglin.animal.ageable.set_age(data, BABY_AGE),
        Nether::Zoglin(zoglin) if random.next_float() < BABY_CHANCE => zoglin.set_baby(true, data, &mut mob.living.attributes),
        _ => {}
    }
}

pub fn follow_age(entity: &mut Entity) {
    let mob = mob_mut(&mut entity.behavior);
    if let MobKind::Nether(Nether::Hoglin(hoglin)) = &mut mob.kind {
        hoglin.follow_age(&mut mob.living.attributes);
    }
}

pub fn converted(from: &Entity, to: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(old) = state(from) else {
        return;
    };
    let (was_baby, was_hoglin) = (old.baby(), matches!(old.kind, MobKind::Nether(Nether::Hoglin(_))));
    let Entity { data, behavior, .. } = to;
    let Behavior::Mob(new) = behavior else {
        return;
    };
    let MobKind::Nether(Nether::Zoglin(zoglin)) = &mut new.kind else {
        return;
    };
    if was_baby {
        zoglin.set_baby(true, data, &mut new.living.attributes);
    }
    if was_hoglin {
        new.can_pick_up_loot = false;
        add_effect(to, EffectInstance::new(NAUSEA, NAUSEA_TICKS, 0, false, true), effects);
    }
}

pub fn throw_push(random: &mut impl RandomSource, power: f64, from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
    if power <= 0.0 {
        return None;
    }
    let angle = (random.next_int_bounded(THROW_ANGLE_SPREAD) - THROW_ANGLE_OFFSET) as f32;
    let scale = power * f64::from(random.next_float() * THROW_SCALE + THROW_MIN);
    let [x, _, z] = normalize([to[0] - from[0], 0.0, to[2] - from[2]]).map(|axis| axis * scale);
    let (cos, sin) = (f64::from(mth::cos(f64::from(angle))), f64::from(mth::sin(f64::from(angle))));
    let lift = power * f64::from(random.next_float()) * THROW_LIFT;
    Some([x * cos + z * sin, lift, z * cos - x * sin])
}

pub fn hoglin_voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Hurt => "minecraft:entity.hoglin.hurt",
        Voice::Death => "minecraft:entity.hoglin.death",
        Voice::Ambient | Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn zoglin_voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Hurt => "minecraft:entity.zoglin.hurt",
        Voice::Death => "minecraft:entity.zoglin.death",
        Voice::Ambient | Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound(zoglin: bool) -> StepSound {
    let sound = if zoglin { "minecraft:entity.zoglin.step" } else { "minecraft:entity.hoglin.step" };
    StepSound::Fixed { sound: sound_id(sound).into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}
