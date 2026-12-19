use calcite_math::JavaFloat;
use calcite_data::entity_data_ids::{AREA_EFFECT_CLOUD_DATA_PARTICLE, AREA_EFFECT_CLOUD_DATA_RADIUS, AREA_EFFECT_CLOUD_DATA_WAITING};
use calcite_data::data_serializers;
use calcite_items::{PotionContents, Stored, Value, component_id, decode_component, decode_typed_particle, encode_component, encode_typed_particle, write_particle};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{EntityValue, Particle};

use super::data::SynchedData;
use super::members::Member;
use super::tick::Effect;
use super::entity::{Behavior, Entity};
use super::projectile::{brew, with_effect_added};
use crate::game::Problems;
use crate::game::play::EffectInstance;
use crate::physics::Dimensions;

const RADIUS: u8 = AREA_EFFECT_CLOUD_DATA_RADIUS;
const WAITING: u8 = AREA_EFFECT_CLOUD_DATA_WAITING;
const PARTICLE: u8 = AREA_EFFECT_CLOUD_DATA_PARTICLE;
const ENTITY_EFFECT: &str = "minecraft:entity_effect";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const POTION_DURATION_SCALE: &str = "minecraft:potion_duration_scale";
const CUSTOM_PARTICLE: &str = "custom_particle";
const OPAQUE: i32 = 0xFF00_0000_u32 as i32;
const WHITE: i32 = -1;
const DEFAULT_RADIUS: f32 = 3.0;
const MAX_RADIUS: f32 = 32.0;
const MINIMAL_RADIUS: f32 = 0.5;
const HEIGHT: f32 = 0.5;
const EYE_FRACTION: f32 = 0.85;
const INFINITE_DURATION: i32 = -1;
const DEFAULT_WAIT_TIME: i32 = 20;
const DEFAULT_REAPPLICATION_DELAY: i32 = 20;
const APPLICATION_PERIOD: i32 = 5;

pub struct CloudState {
    pub potion: Option<Value>,
    pub duration_scale: f32,
    pub duration: i32,
    pub wait_time: i32,
    pub reapplication_delay: i32,
    pub duration_on_use: i32,
    pub radius_on_use: f32,
    pub radius_per_tick: f32,
    pub owner: Option<u128>,
    pub victims: Vec<(Member, i32)>,
    custom_particle: Option<(u32, Value)>,
}

pub fn implicit_components(cloud: &CloudState) -> Vec<(u16, Value)> {
    let potion = match &cloud.potion {
        Some(potion) => component_id(POTION_CONTENTS).map(|id| (id, potion.clone())),
        None => super::loot_facts::component_value(POTION_CONTENTS, &Tag::Compound(Compound::new())),
    };
    let scale = super::loot_facts::component_value(POTION_DURATION_SCALE, &Tag::Float(cloud.duration_scale));
    potion.into_iter().chain(scale).collect()
}

fn effect_particle(color: i32) -> EntityValue {
    let kind = calcite_data::particle_id(ENTITY_EFFECT);
    EntityValue::Particle(Particle { kind, color: Some(color) })
}

pub fn radius(data: &SynchedData) -> f32 {
    match data.get(RADIUS) {
        EntityValue::Float(radius) => *radius,
        _ => DEFAULT_RADIUS,
    }
}

pub fn set_radius(data: &mut SynchedData, radius: f32) {
    data.set(RADIUS, EntityValue::Float(radius.java_clamp(0.0, MAX_RADIUS)));
}

pub fn dimensions(data: &SynchedData) -> Dimensions {
    Dimensions { width: radius(data) * 2.0, height: HEIGHT, eye_height: HEIGHT * EYE_FRACTION }
}

impl CloudState {
    pub fn new() -> (CloudState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::Float(DEFAULT_RADIUS));
        data.define(EntityValue::Bool(false));
        data.define(effect_particle(WHITE));
        let state = CloudState {
            potion: None,
            duration_scale: 1.0,
            duration: INFINITE_DURATION,
            wait_time: DEFAULT_WAIT_TIME,
            reapplication_delay: DEFAULT_REAPPLICATION_DELAY,
            duration_on_use: 0,
            radius_on_use: 0.0,
            radius_per_tick: 0.0,
            owner: None,
            victims: Vec::new(),
            custom_particle: None,
        };
        (state, data)
    }

    pub fn contents(&self) -> Option<PotionContents<'_>> {
        self.potion.as_ref().map(PotionContents::of)
    }

    pub fn set_potion(&mut self, data: &mut SynchedData, potion: Option<Value>) {
        self.potion = potion;
        self.update_particle(data, false);
    }

    pub fn add_effect(&mut self, data: &mut SynchedData, effect: &EffectInstance) {
        let contents = with_effect_added(self.potion.take(), effect);
        self.set_potion(data, Some(contents));
    }

    pub fn set_custom_particle(&mut self, data: &mut SynchedData, particle: Option<(u32, Value)>) {
        self.custom_particle = particle;
        self.update_particle(data, true);
    }

    fn update_particle(&self, data: &mut SynchedData, fresh: bool) {
        let Some((kind, options)) = &self.custom_particle else {
            let color = brew(self.contents()).color | OPAQUE;
            return data.set(PARTICLE, effect_particle(color));
        };
        let mut encoded = Vec::new();
        write_particle(*kind, options, &mut encoded);
        let value = EntityValue::Raw(i32::from(data_serializers::PARTICLE), encoded);
        if fresh && !simple(options) {
            data.replace(PARTICLE, value);
        } else {
            data.set(PARTICLE, value);
        }
    }

    pub fn effects(&self) -> Vec<EffectInstance> {
        brew(self.contents()).effects.into_iter().map(|effect| effect.with_scaled_duration(self.duration_scale)).collect()
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, problems: &mut Problems) -> i32 {
        let int = |key: &str, default: i32| tag.int(key).unwrap_or(default);
        let float = |key: &str, default: f32| tag.float(key).unwrap_or(default);
        self.duration = int("Duration", INFINITE_DURATION);
        self.wait_time = int("WaitTime", DEFAULT_WAIT_TIME);
        self.reapplication_delay = int("ReapplicationDelay", DEFAULT_REAPPLICATION_DELAY);
        self.duration_on_use = int("DurationOnUse", 0);
        self.radius_on_use = float("RadiusOnUse", 0.0);
        self.radius_per_tick = float("RadiusPerTick", 0.0);
        set_radius(data, float("Radius", DEFAULT_RADIUS));
        self.owner = match tag.int_array("Owner") {
            Some(&[a, b, c, d]) => Some([a, b, c, d].iter().fold(0, |uuid, &part| uuid << 32 | u128::from(part as u32))),
            _ => None,
        };
        let custom = tag.get(CUSTOM_PARTICLE).and_then(|saved| problems.read(CUSTOM_PARTICLE, saved, decode_typed_particle(&Stored, saved)));
        self.set_custom_particle(data, custom);
        let id = component_id(POTION_CONTENTS).expect("vanilla has potion contents");
        let potion = tag.get("potion_contents").and_then(|stored| decode_component(&Stored, id, stored).result_or_partial());
        self.set_potion(data, potion);
        self.duration_scale = float("potion_duration_scale", 1.0);
        int("Age", 0)
    }

    pub fn save(&self, data: &SynchedData, tick_count: i32, put: &mut impl FnMut(&str, Tag)) {
        put("Age", Tag::Int(tick_count));
        put("Duration", Tag::Int(self.duration));
        put("WaitTime", Tag::Int(self.wait_time));
        put("ReapplicationDelay", Tag::Int(self.reapplication_delay));
        put("DurationOnUse", Tag::Int(self.duration_on_use));
        put("RadiusOnUse", Tag::Float(self.radius_on_use));
        put("RadiusPerTick", Tag::Float(self.radius_per_tick));
        put("Radius", Tag::Float(radius(data)));
        if let Some((kind, options)) = &self.custom_particle {
            put(CUSTOM_PARTICLE, encode_typed_particle(*kind, options));
        }
        if let Some(owner) = self.owner {
            put("Owner", Tag::from_uuid(owner));
        }
        if let Some(potion) = &self.potion {
            let id = component_id(POTION_CONTENTS).expect("vanilla has potion contents");
            put("potion_contents", encode_component(id, potion));
        }
        if self.duration_scale != 1.0 {
            put("potion_duration_scale", Tag::Float(self.duration_scale));
        }
    }
}

fn simple(options: &Value) -> bool {
    matches!(options, Value::Record(fields) if fields.is_empty())
}

fn state(entity: &mut Entity) -> &mut CloudState {
    match &mut entity.behavior {
        Behavior::Cloud(cloud) => cloud,
        _ => unreachable!("only clouds linger"),
    }
}

pub fn owner(entity: &Entity) -> Option<u128> {
    match &entity.behavior {
        Behavior::Cloud(cloud) => cloud.owner,
        _ => None,
    }
}

pub fn resize(entity: &mut Entity, by: f32) {
    let resized = radius(&entity.data) + by;
    set_radius(&mut entity.data, resized);
}

pub fn resized(entity: &mut Entity, from: f32, by: f32) -> Option<f32> {
    let radius = from + by;
    if radius < MINIMAL_RADIUS {
        return None;
    }
    set_radius(&mut entity.data, radius);
    Some(radius)
}

pub fn tick(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let tick_count = entity.tick_count;
    let cloud = state(entity);
    if cloud.duration != INFINITE_DURATION && tick_count - cloud.wait_time >= cloud.duration {
        effects.push(Effect::Discard);
        return;
    }
    let should_wait = tick_count < cloud.wait_time;
    let per_tick = cloud.radius_per_tick;
    if entity.data.boolean(WAITING) != should_wait {
        entity.data.set(WAITING, EntityValue::Bool(should_wait));
    }
    if should_wait {
        return;
    }
    let mut radius = radius(&entity.data);
    if per_tick != 0.0 {
        let Some(grown) = resized(entity, radius, per_tick) else {
            effects.push(Effect::Discard);
            return;
        };
        radius = grown;
    }
    if tick_count % APPLICATION_PERIOD == 0 {
        effects.push(Effect::Linger(radius));
    }
}
