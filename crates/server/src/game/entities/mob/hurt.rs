use calcite_data::attribute_ids::{ARMOR, ARMOR_TOUGHNESS, KNOCKBACK_RESISTANCE};
use calcite_data::damage_tags::{
    BYPASSES_ARMOR, BYPASSES_COOLDOWN, BYPASSES_EFFECTS, BYPASSES_INVULNERABILITY, BYPASSES_RESISTANCE, DAMAGES_HELMET, IS_FALL,
    IS_FIRE, IS_FREEZING, NO_IMPACT, NO_KNOCKBACK,
};
use calcite_data::effect_ids::{FIRE_RESISTANCE, RESISTANCE};
use calcite_items::EquipmentSlot;
use calcite_protocol::play::{self, DamageEvent};

use super::death::die;
use super::shielding::{apply_item_blocking, blocked_sound};
use super::totem::check_totem_death_protection;
use super::living::{health, set_health};
use super::voice::{Voice, sound_id};
use crate::game::play::body::Footstep;
use calcite_data::damage_type_ids::THORNS;
use super::{MobState, mob_mut};
use crate::game::combat_rules::{ARMOR_EFFECTIVENESS, damage_after_armor, knockback};
use crate::game::enchanted::{DAMAGE_PROTECTION, immunity_reads_loot, worn};
use crate::game::enchanted_conditions::StruckVictim;
use calcite_data::reads_loot;
use calcite_random::LegacyRandom;
use crate::game::effect_rules::damage_after_resistance;
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::{ENTITY_DAMAGE, game_event};
use crate::game::play::{Custom, DamageSource, Fall, FallLocation, Victim, after_protection, living_killer, stat_amount};
use crate::world::World;

const ENTITY_TYPES: &str = "minecraft:entity_type";
const FREEZE_HURTS_EXTRA: &str = "minecraft:freeze_hurts_extra_types";
pub(super) const FALL_DAMAGE_IMMUNE: &str = "minecraft:fall_damage_immune";
const FREEZE_MULTIPLIER: f32 = 5.0;
const HELMET_FACTOR: f32 = 0.75;
const COOLDOWN_THRESHOLD: i32 = 10;
const COOLDOWN_TICKS: i32 = 20;
const HURT_TICKS: i32 = 10;
pub(super) const PLAYER_MEMORY_TICKS: i32 = 100;
const KNOCKBACK_POWER: f32 = 0.4;
const THORNS_SOUND: &str = "minecraft:enchant.thorns.hit";

pub struct Place<'a> {
    pub world: &'a World,
    pub level: usize,
    pub store: Option<&'a Entities>,
}

pub fn in_entity_tag(kind: usize, tag: &str) -> bool {
    calcite_data::tagged(ENTITY_TYPES, tag, kind as u32)
}

pub fn invulnerable_to(entity: &Entity, source: &DamageSource, place: &Place) -> bool {
    let invulnerable = entity.invulnerable || entity.invulnerable_time > 0;
    if super::nether::reflected_fireball(entity, source) {
        return invulnerable && !source.is(BYPASSES_INVULNERABILITY);
    }
    entity.removed
        || super::hostile::breeze_immune_to(entity, source)
        || super::hostile::warden_shielded_from(entity, source)
        || invulnerable && !source.is(BYPASSES_INVULNERABILITY) && !source.is_creative_player()
        || source.is(IS_FIRE) && entity.fire_immune()
        || source.is(IS_FALL) && in_entity_tag(entity.kind, FALL_DAMAGE_IMMUNE)
        || super::state(entity).is_some_and(|mob| immune_through_worn(entity, &worn_by(mob), source, place))
}

fn immune_through_worn(entity: &Entity, worn: &[(u32, i32)], source: &DamageSource, place: &Place) -> bool {
    StruckVictim::of_entity(entity, &place.world.levels[place.level], source, immunity_reads_loot(worn)).immune(worn)
}

fn worn_by(mob: &MobState) -> Vec<(u32, i32)> {
    worn(EquipmentSlot::VALUES.into_iter().filter_map(|slot| mob.equipment.get(slot).map(|stack| (slot, stack))))
}

pub fn dead_or_dying(entity: &Entity) -> bool {
    let mob = super::state(entity).expect("only mobs are hurt as mobs");
    health(&entity.data) <= 0.0 || mob.combat.dead
}

pub fn hurt(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    hurt_possibly_by_water(entity, source, (amount, false), place, effects)
}

pub fn hurt_with_clean_water(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    hurt_possibly_by_water(entity, source, (amount, true), place, effects)
}

fn hurt_possibly_by_water(entity: &mut Entity, source: &DamageSource, (amount, clean_water): (f32, bool), place: &Place, effects: &mut Vec<Effect>) -> bool {
    if super::dragon::is_dragon(entity) {
        return super::dragon::hurt(entity, source, amount, place, effects);
    }
    if super::hostile::is_enderman(entity) {
        return super::hostile::enderman_hurt(entity, source, (amount, clean_water), place, effects);
    }
    if super::golem::is_shulker(entity) {
        return super::golem::shulker_hurt(entity, source, amount, place, effects);
    }
    if let Some(immune) = super::hostile::sulfur_hurt(entity, source, amount, place, effects) {
        return immune;
    }
    if let Some(hurt) = super::hostile::creaking_hurt(entity, source, place, effects) {
        return hurt;
    }
    hurt_server(entity, source, amount, place, effects)
}

pub(super) fn hurt_server(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) -> bool {
    if super::armor_stand(entity).is_some() {
        return super::armor_stand::hurt(entity, source, place, effects);
    }
    if super::allay::spared(entity, source) {
        return false;
    }
    if super::hostile::wither_refuses_hurt(entity, source, place) {
        return false;
    }
    effects.extend(super::raider::raider_hurt(entity, &place.world.levels[place.level]));
    super::guardian::hurt_by(entity, source, effects);
    super::bat::hurt_by(entity, source, place);
    super::fauna::panda_hurt_server(entity);
    super::axolotl::hurt_roll(entity, source, amount);
    let amount = super::armadillo_view::hurt_amount(entity, amount);
    let reflected = super::nether::reflected_fireball(entity, source);
    let amount = super::nether::reflected_damage(entity, source, amount);
    let cracks = super::golem::crackiness_of(entity);
    let struck = hurt_living(entity, source, amount, place, effects);
    if let Some(player) = source.player_cause()
        && let Some(struck) = &struck
    {
        effects.push(Effect::HurtByPlayer(player, Box::new(source.hurt((struck.dealt, struck.taken, struck.blocked)))));
    }
    let hurt = struck.filter(Struck::success);
    if hurt.is_some() {
        effects.extend(super::zombie::reinforcement_call(entity, source, place));
        super::equine::hurt_server(entity);
        effects.extend(super::golem::crack_sound(entity, cracks));
    }
    effects.extend(super::hostile::warden_struck(entity, source));
    if hurt.is_some()
        && hurt_in_brain(entity)
        && let Some(attacker) = source.causing.as_ref().filter(|causing| causing.living())
    {
        effects.push(Effect::BrainHurtBy(entity.id, attacker.entity_id));
    }
    hurt.is_some() || reflected
}

struct Struck {
    dealt: f32,
    taken: f32,
    blocked: bool,
}

impl Struck {
    fn success(&self) -> bool {
        !self.blocked || self.taken > 0.0
    }
}

fn hurt_living(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) -> Option<Struck> {
    if invulnerable_to(entity, source, place) {
        return None;
    }
    super::fauna::hurt_server(entity);
    if let super::MobKind::Hostile(hostile) = &mut mob_mut(&mut entity.behavior).kind {
        hostile.hurt_by(source);
    }
    if dead_or_dying(entity) {
        return None;
    }
    if source.is(IS_FIRE) && mob_mut(&mut entity.behavior).living.effects.has(FIRE_RESISTANCE) {
        return None;
    }
    crate::game::entities::mob_sleep::wake(entity, place.world, place.level, effects);
    mob_mut(&mut entity.behavior).living.no_action_time = 0;
    let mut damage = amount;
    if damage < 0.0 {
        damage = 0.0;
    }
    let original = damage;
    let shielded = apply_item_blocking(entity, source, damage, place, effects);
    let blocked = shielded.is_some();
    damage -= shielded.as_ref().map_or(0.0, |shielded| shielded.amount);
    if source.is(IS_FREEZING) && in_entity_tag(entity.kind, FREEZE_HURTS_EXTRA) {
        damage *= FREEZE_MULTIPLIER;
    }
    if source.is(DAMAGES_HELMET) && mob_mut(&mut entity.behavior).equipment.get(EquipmentSlot::Head).is_some() {
        damage *= HELMET_FACTOR;
    }
    if !damage.is_finite() {
        damage = f32::MAX;
    }
    let combat = &mob_mut(&mut entity.behavior).combat;
    let full = !(combat.damage_cooldown > COOLDOWN_THRESHOLD && !source.is(BYPASSES_COOLDOWN));
    if full {
        let mob = mob_mut(&mut entity.behavior);
        mob.combat.last_hurt = damage;
        mob.combat.damage_cooldown = COOLDOWN_TICKS;
        actually_hurt(entity, source, damage, place, effects);
        super::armadillo_view::after_hurt(entity, source, effects);
        mob_mut(&mut entity.behavior).living.hurt_time = HURT_TICKS;
    } else {
        let last_hurt = combat.last_hurt;
        if damage <= last_hurt {
            return None;
        }
        actually_hurt(entity, source, damage - last_hurt, place, effects);
        super::armadillo_view::after_hurt(entity, source, effects);
        mob_mut(&mut entity.behavior).combat.last_hurt = damage;
    }
    if let Some(attacker) = &source.causing {
        let tick_count = entity.tick_count;
        let anger = source.angers(entity.kind);
        if anger && attacker.living() {
            super::villager_life::hurt_by(entity, attacker, effects);
        }
        mob_mut(&mut entity.behavior).combat.remember(attacker, tick_count, PLAYER_MEMORY_TICKS, anger);
    }
    if full {
        match shielded.filter(|_| blocked) {
            Some(shielded) => effects.extend(shielded.sound.map(|sound| blocked_sound(entity, sound, place))),
            None => effects.push(Effect::ToTrackers(play::damage_event(&DamageEvent {
            entity_id: entity.id,
            damage_type: source.kind as i32,
            cause: source.causing.as_ref().map(|causing| causing.entity_id),
            direct: source.direct.as_ref().map(|direct| direct.entity_id),
            position: source.position,
            }))),
        }
        if !source.is(NO_IMPACT) && (!blocked || damage > 0.0) {
            entity.sync_velocity = true;
        }
        if !source.is(NO_KNOCKBACK) && !(blocked && damage <= 0.0) {
            deal_default_knockback(entity, source, damage, effects);
        }
    }
    let position = (entity.body.position, super::nautilus::sound_wetness(entity));
    let silent = entity.silent();
    if dead_or_dying(entity) {
        if !check_totem_death_protection(entity, source, effects) {
            if full {
                let Entity { data, random, behavior, .. } = entity;
                effects.extend(mob_mut(behavior).make_sound(data, random, position, Voice::Death));
                effects.extend(secondary_hurt_sound(source, position.0, silent));
            }
            die(entity, source, place, effects);
        }
    } else if full {
        if super::is_mob(entity) {
            super::tick::reset_ambient_sound_time(entity);
        }
        let Entity { data, random, behavior, .. } = entity;
        let mob = mob_mut(behavior);
        effects.extend(mob.make_hurt_sound(data, random, position, source));
        effects.extend(secondary_hurt_sound(source, position.0, silent));
    }
    let game_time = place.world.levels[place.level].game_time();
    let died = dead_or_dying(entity);
    let attacker = source.causing.as_ref().filter(|causing| causing.mob || causing.player).map(|causing| causing.entity_id);
    let struck = Struck { dealt: original, taken: damage, blocked };
    let combat = &mut mob_mut(&mut entity.behavior).combat;
    if struck.success() {
        combat.last_damage = Some((source.kind, game_time));
        if !died {
            combat.last_blow = Some((source.catalyst_blow(), game_time));
            combat.last_blow_worn = living_killer(source).map(<[_]>::to_vec);
        }
        combat.last_attacker = attacker;
    }
    if struck.success() {
        super::infested::hurt(entity, place.world.difficulty, effects);
    }
    super::aquatic::hurt(entity, effects).then_some(struck)
}

fn hurt_in_brain(entity: &Entity) -> bool {
    super::nether::hurt_in_brain(entity) || super::nautilus::is_nautilus(entity)
}

pub fn brain_hurt_by(ctx: &mut super::view::MobCtx<'_>, attacker: i32) {
    super::nether::brain_hurt_by(ctx, attacker);
    super::nautilus::brain_hurt_by(ctx, attacker);
}

fn secondary_hurt_sound(source: &DamageSource, position: [f64; 3], silent: bool) -> Option<Effect> {
    (!silent && source.kind == THORNS.get()).then(|| Effect::Sound(Footstep { sound: sound_id(THORNS_SOUND).into(), volume: 1.0, pitch: 1.0, position }, super::monster::HOSTILE))
}

pub(super) fn deal_default_knockback(entity: &mut Entity, source: &DamageSource, damage: f32, effects: &mut Vec<Effect>) {
    let (xd, zd) = source.knockback_direction(entity.body.position);
    knock_back(entity, source, (f64::from(KNOCKBACK_POWER), xd, zd), (damage, false), effects);
}

pub fn knock_back(entity: &mut Entity, source: &DamageSource, (power, xd, zd): (f64, f64, f64), (damage, from_effect): (f32, bool), effects: &mut Vec<Effect>) {
    if let Some(sound) = super::hostile::sulfur_knock_back(entity, source, (power, xd, zd), damage, from_effect) {
        effects.extend(sound);
        return;
    }
    if super::hostile::creaking_frozen(entity) || super::dragon::refuses_knockback(entity) {
        return;
    }
    let Entity { body, random, behavior, .. } = entity;
    let resistance = mob_mut(behavior).living.attributes.value(KNOCKBACK_RESISTANCE);
    knockback(body, random, resistance, power, xd, zd);
}

fn actually_hurt(entity: &mut Entity, source: &DamageSource, amount: f32, place: &Place, effects: &mut Vec<Effect>) {
    super::equine::camel_hurt(entity, &place.world.levels[place.level], effects);
    super::golem::copper_hurt(entity);
    if super::fauna::actually_hurt(entity, source, amount, place, effects) || invulnerable_to(entity, source, place) {
        return;
    }
    if !source.is(BYPASSES_ARMOR) && super::equine::equine(entity).is_some_and(|equine| equine.breed == super::equine::Breed::Horse) {
        super::wear::wear_body(entity, source, amount, place, effects);
    }
    let tick_count = entity.tick_count as u32;
    let uuid = entity.uuid;
    let climbed = entity.body.last_climbable().map(|pos| place.world.block_state(place.level, pos));
    let fall = Fall { distance: entity.body.fall_distance as f32, location: FallLocation::current(climbed, entity.in_water()) };
    let alive = !entity.removed && health(&entity.data) > 0.0;
    let name = entity.display_name(None);
    let damaged = game_event(entity, ENTITY_DAMAGE);
    let weapon = source.direct.as_ref().and_then(|direct| direct.weapon.as_ref());
    let reads = weapon.is_some_and(|weapon| reads_loot(&weapon.enchantments(), ARMOR_EFFECTIVENESS))
        || super::state(entity).is_some_and(|mob| reads_loot(&worn_by(mob), DAMAGE_PROTECTION));
    let struck = StruckVictim::of_entity(entity, &place.world.levels[place.level], source, reads);
    let Entity { data, behavior, random, .. } = entity;
    let mob = mob_mut(behavior);
    if let Some(animal) = mob.kind.animal_mut() {
        animal.in_love = 0;
    }
    let mut damage = amount;
    if !source.is(BYPASSES_ARMOR) {
        let armor = mob.living.attributes.value(ARMOR).floor() as f32;
        let toughness = mob.living.attributes.value(ARMOR_TOUGHNESS) as f32;
        damage = damage_after_armor(damage, (armor, toughness), (weapon, |enchantments: &[(u32, i32)], fraction| struck.value(random, (enchantments, ARMOR_EFFECTIVENESS), fraction)));
    }
    damage = after_magic_absorb(mob, (&struck, random), damage, effects);
    damage = super::raider::absorbed_by_witch(mob, uuid, source, damage);
    let original = damage;
    let absorption = mob.living.absorption;
    damage = (damage - absorption).max(0.0);
    mob.living.set_absorption(absorption - (original - damage));
    if let (Some(absorbed), Some(player)) = (stat_amount(original - damage), &source.causing) {
        effects.push(Effect::Dealt(player.uuid, Custom::DamageDealtAbsorbed, absorbed));
    }
    if damage != 0.0 {
        let victim = Victim {
            name: &name,
            alive,
            age: tick_count,
            kill_credit: None,
        };
        mob.combat.tracker.record_damage(source, damage, fall, &victim);
        let health = health(data);
        set_health(data, &mob.living, health - damage);
        let absorption = mob.living.absorption;
        mob.living.set_absorption(absorption - damage);
        effects.push(damaged);
    }
}

fn after_magic_absorb(mob: &MobState, (struck, random): (&StruckVictim, &mut LegacyRandom), amount: f32, effects: &mut Vec<Effect>) -> f32 {
    let source = struck.source;
    if source.is(BYPASSES_EFFECTS) {
        return amount;
    }
    let mut damage = amount;
    if let Some(amplifier) = mob.living.effects.amplifier(RESISTANCE)
        && !source.is(BYPASSES_RESISTANCE)
    {
        let before = damage;
        damage = damage_after_resistance(damage, amplifier);
        if let (Some(resisted), Some(player)) = (stat_amount(before - damage), &source.causing) {
            effects.push(Effect::Dealt(player.uuid, Custom::DamageDealtResisted, resisted));
        }
    }
    after_protection(source, damage, || struck.value(random, (&worn_by(mob), DAMAGE_PROTECTION), 0.0))
}
