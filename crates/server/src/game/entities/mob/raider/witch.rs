use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::damage_tags::{IS_FIRE, WITCH_RESISTANT_TO};
use calcite_data::damage_types;
use calcite_data::effect_ids::{FIRE_RESISTANCE, SPEED, WATER_BREATHING};
use calcite_data::entity_data_ids::WITCH_DATA_USING_ITEM;
use calcite_data::registry;
use calcite_items::{EquipmentSlot, ItemStack, PotionContents, Value};
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use super::super::interact::stack_of;
use super::super::living::health;
use super::super::voice::sound_id;
use super::super::{MobKind, add_effect, mob_mut, set_item_slot, state};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::game_event;
use crate::game::entities::projectile::brew;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;
use crate::game::play::item_use::use_duration;

const POTION: &str = "minecraft:potion";
const POTIONS: &str = "minecraft:potion";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const DRINKING: &str = "minecraft:drinking";
const DRINKING_SPEED: f64 = -0.25;
const ADD_VALUE: u8 = 0;
const DRINK_SOUND: &str = "minecraft:entity.witch.drink";
const DRINK_EVENT: &str = "minecraft:drink";
const BREATHING_CHANCE: f32 = 0.15;
const FIRE_CHANCE: f32 = 0.15;
const HEALING_CHANCE: f32 = 0.05;
const SWIFTNESS_CHANCE: f32 = 0.5;
const SWIFTNESS_DISTANCE_SQR: f64 = 121.0;
const MAGIC_CHANCE: f32 = 7.5E-4;
const MAGIC_EVENT: u8 = 15;
const PITCH_BASE: f32 = 0.8;
const PITCH_SPREAD: f32 = 0.4;
const RESISTED_SHARE: f32 = 0.15;

pub struct Witch {
    pub using_time: i32,
    pub heal_cooldown: i32,
    pub may_attack_players: bool,
}

impl Default for Witch {
    fn default() -> Witch {
        Witch { using_time: 0, heal_cooldown: 0, may_attack_players: true }
    }
}

pub struct Drinker {
    pub eyes_in_water: bool,
    pub on_fire: bool,
    pub target_distance_sqr: Option<f64>,
    pub game_time: i64,
}

pub fn drinking(data: &SynchedData) -> bool {
    data.boolean(WITCH_DATA_USING_ITEM)
}

fn witch_mut(entity: &mut Entity) -> Option<&mut Witch> {
    match &mut mob_mut(&mut entity.behavior).kind {
        MobKind::Raider(raider) => raider.witch_mut(),
        _ => None,
    }
}

pub fn potion_stack(item: &str, potion: &str) -> ItemStack {
    let id = registry(POTIONS).and_then(|potions| potions.id_of(potion)).unwrap_or_else(|| panic!("{potion} is a vanilla potion")) as u32;
    let mut stack = stack_of(item);
    stack.set_component(POTION_CONTENTS, Value::Record(vec![Value::Reference(id), Value::Absent, Value::List(Vec::new()), Value::Absent]));
    stack
}

pub fn drink_step(entity: &mut Entity, drinker: &Drinker, effects: &mut Vec<Effect>) {
    if entity.removed || health(&entity.data) <= 0.0 {
        return;
    }
    let Some(witch) = witch_mut(entity) else {
        return;
    };
    witch.heal_cooldown = witch.heal_cooldown.wrapping_sub(1);
    witch.may_attack_players = witch.heal_cooldown <= 0;
    if drinking(&entity.data) {
        finish_drinking(entity, effects);
    } else if let Some(potion) = wanted_potion(entity, drinker) {
        start_drinking(entity, potion, effects);
    }
    if entity.random.next_float() < MAGIC_CHANCE {
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, MAGIC_EVENT)));
    }
}

fn finish_drinking(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(witch) = witch_mut(entity) else {
        return;
    };
    let left = witch.using_time;
    witch.using_time -= 1;
    if left > 0 {
        return;
    }
    entity.data.set(WITCH_DATA_USING_ITEM, EntityValue::Bool(false));
    let held = mob_mut(&mut entity.behavior).equipment.get(EquipmentSlot::MainHand).cloned();
    set_item_slot(entity, EquipmentSlot::MainHand, None, effects);
    if let Some(stack) = held.filter(|stack| stack.item == stack_of(POTION).item)
        && let Some(contents) = stack.component(POTION_CONTENTS)
    {
        let scale = stack.potion_duration_scale();
        for instance in brew(Some(PotionContents::of(contents))).effects {
            add_effect(entity, instance.with_scaled_duration(scale), effects);
        }
    }
    effects.push(game_event(entity, DRINK_EVENT));
    mob_mut(&mut entity.behavior).living.attributes.remove_modifier(MOVEMENT_SPEED, DRINKING);
}

fn wanted_potion(entity: &mut Entity, drinker: &Drinker) -> Option<&'static str> {
    let mob = state(entity)?;
    let has = |effect: usize| mob.living.effects.has(effect);
    let (breathing, fire_resistant, swift) = (has(WATER_BREATHING), has(FIRE_RESISTANCE), has(SPEED));
    let burnt = mob.combat.recent_damage(drinker.game_time).is_some_and(|damage| damage_types()[damage].is(IS_FIRE));
    let hurt = health(&entity.data) < mob.living.max_health();
    let random = &mut entity.random;
    if random.next_float() < BREATHING_CHANCE && drinker.eyes_in_water && !breathing {
        return Some("minecraft:water_breathing");
    }
    if random.next_float() < FIRE_CHANCE && (drinker.on_fire || burnt) && !fire_resistant {
        return Some("minecraft:fire_resistance");
    }
    if random.next_float() < HEALING_CHANCE && hurt {
        return Some("minecraft:healing");
    }
    let far = drinker.target_distance_sqr.is_some_and(|distance| distance > SWIFTNESS_DISTANCE_SQR);
    if random.next_float() < SWIFTNESS_CHANCE && drinker.target_distance_sqr.is_some() && !swift && far {
        return Some("minecraft:swiftness");
    }
    None
}

fn start_drinking(entity: &mut Entity, potion: &str, effects: &mut Vec<Effect>) {
    let stack = potion_stack(POTION, potion);
    let duration = use_duration(&stack);
    set_item_slot(entity, EquipmentSlot::MainHand, Some(stack), effects);
    if let Some(witch) = witch_mut(entity) {
        witch.using_time = duration;
    }
    entity.data.set(WITCH_DATA_USING_ITEM, EntityValue::Bool(true));
    if !entity.data.boolean(SILENT) {
        let pitch = PITCH_BASE + entity.random.next_float() * PITCH_SPREAD;
        let step = Footstep { sound: sound_id(DRINK_SOUND).into(), volume: 1.0, pitch, position: entity.body.position };
        effects.push(Effect::Sound(step, mob_mut(&mut entity.behavior).sound_source()));
    }
    let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
    attributes.replace_modifier(MOVEMENT_SPEED, DRINKING, DRINKING_SPEED, ADD_VALUE);
}

pub fn absorbed_by_witch(mob: &crate::game::entities::mob::MobState, own: u128, source: &DamageSource, damage: f32) -> f32 {
    if !matches!(&mob.kind, MobKind::Raider(raider) if raider.witch().is_some()) {
        return damage;
    }
    let mut damage = damage;
    if source.causing.as_ref().is_some_and(|culprit| culprit.uuid == own) {
        damage = 0.0;
    }
    if source.is(WITCH_RESISTANT_TO) {
        damage *= RESISTED_SHARE;
    }
    damage
}
