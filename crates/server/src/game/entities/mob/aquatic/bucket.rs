use calcite_data::entity_data_ids::{ABSTRACT_FISH_FROM_BUCKET, AXOLOTL_FROM_BUCKET, SULFUR_CUBE_FROM_BUCKET};
use calcite_items::Value;
use calcite_nbt::{Compound, Tag};

use super::super::ageable::Ageable;
use super::super::hostile::{is_sulfur_cube, set_sulfur_from_bucket, sulfur_content_component, sulfur_of_mut};
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is};
use crate::game::entities::leash::drop_leash;
use super::super::living::{health, no_ai, set_health, set_no_ai};
use super::super::voice::sound_id;
use super::super::{MobKind, mob_mut, state};
use super::Aquatic;
use crate::game::entities::data::{GLOWING_FLAG, NO_GRAVITY, SILENT};
use calcite_protocol::play::EntityValue;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;

const WATER_BUCKET: &str = "minecraft:water_bucket";
const EMPTY_BUCKET: &str = "minecraft:bucket";
const SULFUR_CUBE_BUCKET: &str = "minecraft:sulfur_cube_bucket";
const SULFUR_CUBE_PICKUP_SOUND: &str = "minecraft:item.bucket.fill_sulfur_cube";
const BUCKET_ENTITY_DATA: &str = "minecraft:bucket_entity_data";
const SULFUR_AGE: &str = "age";
const SULFUR_AGE_LOCKED: &str = "age_locked";

struct Bucketing {
    bucket: &'static str,
    pickup_sound: &'static str,
    held: &'static str,
}

fn bucket_of(entity: &Entity) -> Option<Bucketing> {
    let water = |bucket, pickup_sound| Some(Bucketing { bucket, pickup_sound, held: WATER_BUCKET });
    match &state(entity)?.kind {
        MobKind::Aquatic(Aquatic::Fish(fish)) => water(fish.bucket(), fish.pickup_sound()),
        MobKind::Axolotl(_) => water(super::super::axolotl::BUCKET, super::super::axolotl::PICKUP_SOUND),
        MobKind::Hostile(_) if is_sulfur_cube(entity) => {
            Some(Bucketing { bucket: SULFUR_CUBE_BUCKET, pickup_sound: SULFUR_CUBE_PICKUP_SOUND, held: EMPTY_BUCKET })
        }
        _ => None,
    }
}

fn from_bucket_slot(entity: &Entity) -> Option<u8> {
    match &state(entity)?.kind {
        MobKind::Aquatic(Aquatic::Fish(fish)) if !fish.tadpole() => Some(ABSTRACT_FISH_FROM_BUCKET),
        MobKind::Axolotl(_) => Some(AXOLOTL_FROM_BUCKET),
        MobKind::Hostile(_) if is_sulfur_cube(entity) => Some(SULFUR_CUBE_FROM_BUCKET),
        _ => None,
    }
}

pub fn copy_from_bucket(from: &Entity, to: &mut Entity) {
    if let (Some(was), Some(slot)) = (from_bucket_slot(from), from_bucket_slot(to)) {
        to.data.set(slot, EntityValue::Bool(from.data.boolean(was)));
    }
}

fn sulfur_bucket_tags(entity: &Entity, tag: &mut Compound) {
    let age = state(entity).and_then(|mob| mob.kind.ageable()).map_or(0, |ageable| ageable.age);
    tag.insert(SULFUR_AGE.to_owned(), Tag::Int(age));
    tag.insert(SULFUR_AGE_LOCKED.to_owned(), Tag::Byte(i8::from(Ageable::age_locked(&entity.data))));
}

fn bucket_entity_data(entity: &Entity) -> Compound {
    let mob = state(entity).expect("only mobs go into buckets");
    let mut tag = Compound::new();
    let flags = [
        ("NoAI", no_ai(&entity.data)),
        ("Silent", entity.data.boolean(SILENT)),
        ("NoGravity", entity.data.boolean(NO_GRAVITY)),
        ("Glowing", entity.glowing_tag),
        ("Invulnerable", entity.invulnerable),
        ("PersistenceRequired", mob.persistence_required),
    ];
    for (key, on) in flags {
        if on {
            tag.insert(key.to_owned(), Tag::Byte(1));
        }
    }
    tag.insert("Health".to_owned(), Tag::Float(health(&entity.data)));
    if let MobKind::Aquatic(Aquatic::Fish(fish)) = &mob.kind {
        fish.bucket_tags(&entity.data, &mut tag);
    }
    if let MobKind::Axolotl(_) = &mob.kind {
        super::super::axolotl::bucket_tags(entity, &mut tag);
    }
    if is_sulfur_cube(entity) {
        sulfur_bucket_tags(entity, &mut tag);
    }
    tag.into_java_order()
}

pub fn bucket_pickup(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let bucketing = bucket_of(entity)?;
    let alive = !entity.removed && health(&entity.data) > 0.0;
    if !held_is(player.held, bucketing.held) || !alive {
        return None;
    }
    let source = mob_mut(&mut entity.behavior).voicing().source;
    let mut effects = Vec::new();
    if !entity.data.boolean(SILENT) {
        let sound = Footstep { sound: sound_id(bucketing.pickup_sound).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
        effects.push(Effect::Sound(sound, source));
    }
    let mut result = entity.named_item(bucketing.bucket);
    result.set_component(BUCKET_ENTITY_DATA, Value::Nbt(Tag::Compound(bucket_entity_data(entity))));
    if let Some(mob) = state(entity)
        && let Some((id, content)) = sulfur_content_component(mob)
    {
        result.set_component(calcite_items::component_name(id), content);
    }
    if let Some(MobKind::Aquatic(Aquatic::Fish(fish))) = state(entity).map(|mob| &mob.kind) {
        for (id, value) in super::fish_variants::implicit_components(fish, &entity.data) {
            result.set_component(calcite_items::component_name(id), value);
        }
    }
    if super::super::axolotl::is_axolotl(entity) {
        result.set_component(super::super::axolotl::VARIANT_COMPONENT, super::super::axolotl::variant_value(&entity.data));
    }
    effects.push(Effect::Bucketed(player.uuid, player.main_hand, Box::new(result)));
    effects.extend(drop_leash(entity, true, true).map(Effect::Unleashed));
    effects.push(Effect::Discard);
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects })
}

pub fn load_bucket_data(entity: &mut Entity, stack: &calcite_items::ItemStack) {
    let tag = match stack.component(BUCKET_ENTITY_DATA) {
        Some(Value::Nbt(Tag::Compound(tag))) => tag.clone(),
        _ => Compound::new(),
    };
    let data = &mut entity.data;
    if let Some(on) = tag.boolean("NoAI") {
        set_no_ai(data, on);
    }
    if let Some(on) = tag.boolean("Silent") {
        data.set(SILENT, EntityValue::Bool(on));
    }
    if let Some(on) = tag.boolean("NoGravity") {
        data.set(NO_GRAVITY, EntityValue::Bool(on));
    }
    if let Some(on) = tag.boolean("Glowing") {
        entity.glowing_tag = on;
        entity.data.set_flag(GLOWING_FLAG, on);
    }
    if let Some(on) = tag.boolean("Invulnerable") {
        entity.invulnerable = on;
    }
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    if tag.boolean("PersistenceRequired") == Some(true) {
        mob.persistence_required = true;
    }
    if let Some(health) = tag.float("Health") {
        set_health(data, &mob.living, health);
    }
    if let MobKind::Aquatic(Aquatic::Fish(fish)) = &mut mob.kind {
        match &mut fish.kind {
            super::fish::FishKind::Tadpole(tadpole) => tadpole.load_bucket_tags(&tag, data),
            _ => super::fish::set_from_bucket(data, true),
        }
    }
    if matches!(mob.kind, MobKind::Axolotl(_)) {
        super::super::axolotl::load_bucket_tags(mob, data, &tag);
        super::super::axolotl::set_from_bucket(data, true);
    }
    if let Some(sulfur) = sulfur_of_mut(mob) {
        sulfur.ageable.set_age(data, tag.int(SULFUR_AGE).unwrap_or(0));
        Ageable::set_age_locked(data, tag.boolean(SULFUR_AGE_LOCKED).unwrap_or(false));
        set_sulfur_from_bucket(data);
    }
}
