use calcite_ai::{Combatant, FloatGoal, HurtByTargetGoal, LookAtMobGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RandomStrollGoal};
use calcite_data::ShapeRule;
use calcite_pathfinding::PathType;
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::voice::{Voice, sound_id};
use super::super::view::MobCtx;
use super::super::{MobKind, MobState, mob_mut, state};
use super::{RAIDER_CLASS, Raider, RaiderClass};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Physique, Place, StepSound};

pub const RAVAGER: &str = "minecraft:ravager";
pub const RAVAGER_CLASS: &str = "Ravager";
pub const EXPERIENCE: i32 = 20;
pub const MAX_HEAD_Y_ROT: i32 = 45;
pub const ATTACK_EVENT: u8 = 4;
pub const ROAR_EVENT: u8 = 69;
const STUN_EVENT: u8 = 39;
const STUN_TICKS: i32 = 40;
const STUN_CHANCE: f64 = 0.5;
const STUNNED_SOUND: &str = "minecraft:entity.ravager.stunned";
pub const ATTACK_REACH_TRIM: f64 = 0.05;
const ATTACK_TICKS: i32 = 10;
const ROAR_TICKS: i32 = 20;
const ROAR_AT: i32 = 10;
const BASE_SPEED: f64 = 0.3;
const ATTACK_SPEED: f64 = 0.35;
const TARGET_INTERVAL: i32 = 10;
const SPEED_LERP: f64 = 0.1;
const LEAF_REACH: f64 = 0.2;
const STUN_PARTICLE_CHANCE: i32 = 6;
const STEP_VOLUME: f32 = 0.15;
const MELEE_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.4;
const PLAYER_LOOK: f32 = 6.0;
const MOB_LOOK: f32 = 8.0;
const PLAYER: &[&str] = &["minecraft:player"];
const VILLAGERS: &str = "AbstractVillager";
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const ATTACK_TICK: &str = "AttackTick";
const STUN_TICK: &str = "StunTick";
const ROAR_TICK: &str = "RoarTick";
const ATTACK_SOUND: &str = "minecraft:entity.ravager.attack";
const ROAR_SOUND: &str = "minecraft:entity.ravager.roar";
const HOSTILE: i32 = super::super::monster::HOSTILE;

#[derive(Default)]
pub struct Ravager {
    pub attack: i32,
    pub stun: i32,
    pub roar: i32,
}

impl Ravager {
    pub fn busy(&self) -> bool {
        self.attack > 0 || self.stun > 0 || self.roar > 0
    }

    pub fn dazed(&self) -> bool {
        self.stun > 0 || self.roar > 0
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(ATTACK_TICK, Tag::Int(self.attack));
        put(STUN_TICK, Tag::Int(self.stun));
        put(ROAR_TICK, Tag::Int(self.roar));
    }

    pub fn load(&mut self, tag: &Compound) {
        self.attack = tag.int(ATTACK_TICK).unwrap_or(0);
        self.stun = tag.int(STUN_TICK).unwrap_or(0);
        self.roar = tag.int(ROAR_TICK).unwrap_or(0);
    }
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => "minecraft:entity.ravager.ambient",
        Voice::Hurt => "minecraft:entity.ravager.hurt",
        Voice::Death => "minecraft:entity.ravager.death",
        Voice::Step | Voice::Eat => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id("minecraft:entity.ravager.step").into(), volume: STEP_VOLUME, pitch: 1.0 }
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    mob.navigation.malus.set(PathType::Leaves, 0.0);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(4, Box::new(MeleeAttackGoal::new(MELEE_SPEED, true)));
    goals.add_goal(5, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(PLAYER_LOOK)));
    goals.add_goal(10, Box::new(LookAtMobGoal::new(MOB_LOOK)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(2, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true)));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::with(Prey::Class(VILLAGERS), TARGET_INTERVAL, true, Some(grown))));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
}

pub fn ravager_mut(entity: &mut Entity) -> Option<&mut Ravager> {
    match &mut mob_mut(&mut entity.behavior).kind {
        MobKind::Raider(raider) => match &mut raider.class {
            RaiderClass::Ravager(ravager) => Some(ravager),
            _ => None,
        },
        _ => None,
    }
}

pub fn ravager_of(raider: &Raider) -> Option<&Ravager> {
    match &raider.class {
        RaiderClass::Ravager(ravager) => Some(ravager),
        _ => None,
    }
}

pub fn busy(entity: &Entity) -> bool {
    state(entity).and_then(super::raider).and_then(ravager_of).is_some_and(Ravager::busy)
}

pub fn blocked(entity: &mut Entity, effects: &mut Vec<Effect>) -> Option<bool> {
    if ravager_mut(entity)?.roar != 0 {
        return None;
    }
    if entity.random.next_double() >= STUN_CHANCE {
        return Some(false);
    }
    ravager_mut(entity)?.stun = STUN_TICKS;
    effects.extend(own_sound(entity, STUNNED_SOUND));
    effects.push(Effect::EventOf(entity.id, STUN_EVENT));
    Some(true)
}

pub fn is_ravager(entity: &Entity) -> bool {
    state(entity).and_then(super::raider).and_then(ravager_of).is_some()
}

fn own_sound(entity: &Entity, name: &str) -> Option<Effect> {
    (!entity.data.boolean(SILENT)).then(|| Effect::Sound(Footstep { sound: sound_id(name).into(), volume: 1.0, pitch: 1.0, position: entity.body.position }, HOSTILE))
}

impl MobCtx<'_> {
    pub(in crate::game::entities::mob) fn ravager_strike(&mut self) {
        let Some(ravager) = self.raider.as_deref_mut().and_then(Raider::ravager_mut) else {
            return;
        };
        ravager.attack = ATTACK_TICKS;
        self.effects.push(Effect::EventOf(self.id, ATTACK_EVENT));
        if !self.data.boolean(SILENT) {
            let step = Footstep { sound: sound_id(ATTACK_SOUND).into(), volume: 1.0, pitch: 1.0, position: self.me.body.position };
            self.effects.push(Effect::Sound(step, HOSTILE));
        }
    }

    pub(in crate::game::entities::mob) fn ravager_dazed(&self) -> bool {
        self.raider.as_deref().and_then(Raider::ravager).is_some_and(Ravager::dazed)
    }

    pub(in crate::game::entities::mob) fn melee_reach_trim(&self) -> f64 {
        if self.raider.as_deref().and_then(Raider::ravager).is_some() { ATTACK_REACH_TRIM } else { 0.0 }
    }
}

fn grown(target: &Combatant) -> bool {
    !target.baby
}

fn settle_speed(entity: &mut Entity, busy: bool, has_target: bool) {
    let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
    let base = attributes.base(MOVEMENT_SPEED);
    let speed = if busy { 0.0 } else { base + SPEED_LERP * ((if has_target { ATTACK_SPEED } else { BASE_SPEED }) - base) };
    attributes.set_base(MOVEMENT_SPEED, speed);
}

fn trample_leaves(entity: &mut Entity, place: &Place, physique: &Physique, effects: &mut Vec<Effect>) {
    if !entity.body.horizontal_collision() || !place.world.rules.boolean(MOB_GRIEFING) {
        return;
    }
    let area = entity.bounding_box().inflate([LEAF_REACH; 3]);
    let [min, max] = [area.min, area.max].map(|corner| corner.map(|axis| axis.floor() as i32));
    let mut destroyed = false;
    for z in min[2]..=max[2] {
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                if place.world.block_state(place.level, [x, y, z]).block().shape_rule() == ShapeRule::Leaves {
                    effects.push(Effect::DestroyBlock([x, y, z]));
                    destroyed = true;
                }
            }
        }
    }
    if !destroyed && entity.body.on_ground {
        entity.body.jump_from_ground(place, physique);
    }
}

pub fn ai_step(entity: &mut Entity, place: &Place, physique: &Physique, (alive, has_target): (bool, bool), effects: &mut Vec<Effect>) {
    let Some(busy) = state(entity).and_then(super::raider).and_then(ravager_of).map(Ravager::busy) else {
        return;
    };
    if !alive {
        return;
    }
    settle_speed(entity, busy, has_target);
    trample_leaves(entity, place, physique, effects);
    let Some(ravager) = ravager_mut(entity) else {
        return;
    };
    let mut roared = false;
    if ravager.roar > 0 {
        ravager.roar -= 1;
        roared = ravager.roar == ROAR_AT;
    }
    if ravager.attack > 0 {
        ravager.attack -= 1;
    }
    let mut recovered = false;
    let mut stunned = false;
    if ravager.stun > 0 {
        ravager.stun -= 1;
        stunned = true;
        if ravager.stun == 0 {
            ravager.roar = ROAR_TICKS;
            recovered = true;
        }
    }
    if roared {
        effects.push(Effect::Roar);
    }
    if stunned && entity.random.next_int_bounded(STUN_PARTICLE_CHANCE) == 0 {
        entity.random.next_double();
        entity.random.next_double();
    }
    if recovered {
        effects.extend(own_sound(entity, ROAR_SOUND));
    }
}
