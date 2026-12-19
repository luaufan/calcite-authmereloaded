use calcite_data::{entity_type_id, mob_effects};
use calcite_items::{Stored, Value, component_id, decode_component, decode_particle};
use calcite_nbt::{Compound, Tag};

use super::cloud::{self, CloudState};
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::mob::can_be_affected;
use super::projectile::Splash;
use super::create_entity;
use super::flying::Breath;
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::play::EffectInstance;

const AREA_EFFECT_CLOUD: &str = "minecraft:area_effect_cloud";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const LINGER_RADIUS: f32 = 3.0;
const RADIUS_ON_USE: f32 = -0.5;
const LINGER_DURATION: i32 = 600;
const LINGER_WAIT: i32 = 10;
const CLOUD_SCALE: f64 = 0.5;
const DRAGON_BREATH: &str = "minecraft:dragon_breath";
const INSTANT_DAMAGE: &str = "minecraft:instant_damage";
const BREATH_POWER: f32 = 1.0;
const BREATH_RADIUS: f32 = 3.0;
const BREATH_FINAL_RADIUS: f32 = 7.0;
const BREATH_DURATION: i32 = 600;
const BREATH_DURATION_SCALE: f32 = 0.25;
const BREATH_AMPLIFIER: i8 = 1;
const BREATH_EFFECT_DURATION: i32 = 1;
const BREATH_REACH_SQUARED: f64 = 16.0;
const FLAME_RADIUS: f32 = 5.0;
const FLAME_DURATION: i32 = 200;
const FLAME_DURATION_SCALE: f32 = 0.25;

const CREEPER_RADIUS: f32 = 2.5;
const CREEPER_DURATION: i32 = 300;
const CREEPER_DURATION_SCALE: f32 = 0.25;

pub struct EffectCloud {
    pub position: [f64; 3],
    pub effects: Vec<EffectInstance>,
}

struct Dose {
    effects: Vec<EffectInstance>,
    owner: Option<u128>,
    radius: f32,
    center: [f64; 3],
    tick_count: i32,
}

fn cloud_mut(entity: &mut Entity) -> &mut CloudState {
    match &mut entity.behavior {
        Behavior::Cloud(cloud) => cloud,
        _ => unreachable!("only clouds linger"),
    }
}

impl Game {
    fn living_owner(&self, owner: u128) -> bool {
        self.in_game().any(|(_, player)| player.uuid() == owner)
            || self.entities.iter().any(|store| store.entity_with_uuid(owner).and_then(|id| store.get(id)).is_some_and(|entity| matches!(entity.behavior, Behavior::Mob(_))))
    }

    pub(super) fn spawn_cloud(&mut self, level: usize, potion: i32, splash: &Splash, (owner, struck): (Option<u128>, Option<Member>)) {
        let struck_at = match struck {
            Some(Member::Player(connection)) => self.player(connection).map(|player| player.position()),
            Some(Member::Entity(id)) => self.entities[level].get(id).map(|entity| entity.body.position),
            None => None,
        };
        let Some(position) = struck_at.or_else(|| self.entities[level].get(potion).map(|entity| entity.body.position)) else {
            return;
        };
        let Some(mut entity) = entity_type_id(AREA_EFFECT_CLOUD).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        entity.body.position = position;
        entity.apply_components(&splash.item);
        let owner = owner.filter(|owner| self.living_owner(*owner));
        let Entity { data, behavior, .. } = &mut entity;
        let Behavior::Cloud(state) = behavior else {
            return;
        };
        state.owner = owner;
        cloud::set_radius(data, LINGER_RADIUS);
        state.radius_on_use = RADIUS_ON_USE;
        state.duration = LINGER_DURATION;
        state.wait_time = LINGER_WAIT;
        state.radius_per_tick = -cloud::radius(data) / state.duration as f32;
        if let Some(contents) = splash.item.component(POTION_CONTENTS) {
            state.set_potion(data, Some(contents.clone()));
        }
        state.duration_scale = splash.item.potion_duration_scale();
        self.spawn_entity(level, entity);
    }

    pub(in crate::game) fn spawn_effect_cloud(&mut self, level: usize, cloud: &EffectCloud) {
        let Some(mut entity) = entity_type_id(AREA_EFFECT_CLOUD).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        entity.body.position = cloud.position;
        let Entity { data, behavior, .. } = &mut entity;
        let Behavior::Cloud(state) = behavior else {
            return;
        };
        cloud::set_radius(data, CREEPER_RADIUS);
        state.radius_on_use = RADIUS_ON_USE;
        state.wait_time = LINGER_WAIT;
        state.duration = CREEPER_DURATION;
        state.duration_scale = CREEPER_DURATION_SCALE;
        state.radius_per_tick = -cloud::radius(data) / state.duration as f32;
        for effect in &cloud.effects {
            state.add_effect(data, effect);
        }
        self.spawn_entity(level, entity);
    }

    pub(in crate::game) fn spawn_breath(&mut self, level: usize, breath: &Breath) {
        let near = self.living_near(level, &breath.reach).into_iter().map(|living| living.position).find(|position| distance_squared(breath.at, *position) < BREATH_REACH_SQUARED);
        let Some(mut entity) = entity_type_id(AREA_EFFECT_CLOUD).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        entity.body.position = near.unwrap_or(breath.at);
        let owner = breath.owner.filter(|owner| self.living_owner(*owner));
        let Entity { data, behavior, .. } = &mut entity;
        let Behavior::Cloud(state) = behavior else {
            return;
        };
        state.owner = owner;
        state.set_custom_particle(data, Some(dragon_breath()));
        cloud::set_radius(data, BREATH_RADIUS);
        state.duration = BREATH_DURATION;
        state.radius_per_tick = (BREATH_FINAL_RADIUS - cloud::radius(data)) / state.duration as f32;
        state.duration_scale = BREATH_DURATION_SCALE;
        state.set_potion(data, Some(breath_potion()));
        self.spawn_entity(level, entity);
    }

    pub(in crate::game) fn spawn_dragon_flame(&mut self, level: usize, position: [f64; 3], owner: u128) -> Option<i32> {
        let mut entity = entity_type_id(AREA_EFFECT_CLOUD).and_then(|kind| create_entity(kind, self.shared.next_entity_id()))?;
        entity.body.position = position;
        let id = entity.id;
        let Entity { data, behavior, .. } = &mut entity;
        let Behavior::Cloud(state) = behavior else {
            return None;
        };
        state.owner = Some(owner);
        cloud::set_radius(data, FLAME_RADIUS);
        state.duration = FLAME_DURATION;
        state.set_custom_particle(data, Some(dragon_breath()));
        state.duration_scale = FLAME_DURATION_SCALE;
        state.add_effect(data, &EffectInstance::new(calcite_data::effect_ids::INSTANT_DAMAGE, 0, 0, false, true));
        self.spawn_entity(level, entity);
        Some(id)
    }

    fn dose(&mut self, level: usize, id: i32, radius: f32) -> Option<Dose> {
        let entity = self.entities[level].get_mut(id)?;
        let (tick_count, center) = (entity.tick_count, entity.body.position);
        let cloud = cloud_mut(entity);
        cloud.victims.retain(|(_, until)| tick_count < *until);
        let effects = cloud.effects();
        if effects.is_empty() {
            cloud.victims.clear();
            return None;
        }
        Some(Dose { effects, owner: cloud.owner, radius, center, tick_count })
    }

    pub(in crate::game) fn linger(&mut self, level: usize, id: i32, radius: f32) {
        let Some(mut dose) = self.dose(level, id, radius) else {
            return;
        };
        let Some(area) = self.entities[level].get(id).map(|entity| entity.bounding_box()) else {
            return;
        };
        for target in self.splashed(level, &area) {
            let known = self.entities[level].get_mut(id).is_some_and(|entity| cloud_mut(entity).victims.iter().any(|(member, _)| *member == target.member));
            if known || !dose.effects.iter().any(|effect| can_be_affected(target.kind, effect.effect)) {
                continue;
            }
            let [dx, dz] = [target.position[0] - dose.center[0], target.position[2] - dose.center[2]];
            if dx * dx + dz * dz > f64::from(dose.radius * dose.radius) {
                continue;
            }
            if let Some(entity) = self.entities[level].get_mut(id) {
                let cloud = cloud_mut(entity);
                cloud.victims.push((target.member, dose.tick_count + cloud.reapplication_delay));
            }
            let source = self.effect_damage(level, id, dose.owner, None);
            for effect in &dose.effects {
                if mob_effects()[effect.effect].instantaneous {
                    self.apply_instant(level, target.member, effect, CLOUD_SCALE, &source);
                } else {
                    self.add_member_effect(level, target.member, effect.clone(), Some(Target::Entity(level, id)));
                }
            }
            if !self.used_cloud(level, id, &mut dose) {
                self.discard_entity(level, id);
                return;
            }
        }
    }

    fn used_cloud(&mut self, level: usize, id: i32, dose: &mut Dose) -> bool {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return false;
        };
        let (radius_on_use, duration_on_use) = (cloud_mut(entity).radius_on_use, cloud_mut(entity).duration_on_use);
        if radius_on_use != 0.0 {
            let Some(radius) = cloud::resized(entity, dose.radius, radius_on_use) else {
                return false;
            };
            dose.radius = radius;
        }
        let cloud = cloud_mut(entity);
        if duration_on_use != 0 && cloud.duration != -1 {
            cloud.duration += duration_on_use;
            if cloud.duration <= 0 {
                return false;
            }
        }
        true
    }
}

fn distance_squared(from: [f64; 3], to: [f64; 3]) -> f64 {
    [0, 1, 2].map(|axis| to[axis] - from[axis]).iter().map(|offset| offset * offset).sum()
}

fn dragon_breath() -> (u32, Value) {
    let kind = calcite_data::particle_id(DRAGON_BREATH) as u32;
    let mut options = Compound::new();
    options.insert("power".to_owned(), Tag::Float(BREATH_POWER));
    let options = decode_particle(&Stored, kind, &Tag::Compound(options)).into_result().expect("a power is dragon breath's options");
    (kind, options)
}

fn breath_potion() -> Value {
    let mut effect = Compound::new();
    effect.insert("id".to_owned(), Tag::String(INSTANT_DAMAGE.to_owned()));
    effect.insert("amplifier".to_owned(), Tag::Byte(BREATH_AMPLIFIER));
    effect.insert("duration".to_owned(), Tag::Int(BREATH_EFFECT_DURATION));
    let mut contents = Compound::new();
    contents.insert("custom_effects".to_owned(), Tag::List(vec![Tag::Compound(effect)]));
    let id = component_id(POTION_CONTENTS).expect("vanilla has potion contents");
    decode_component(&Stored, id, &Tag::Compound(contents)).into_result().expect("one instant damage effect is potion contents")
}
