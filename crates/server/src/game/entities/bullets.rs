use calcite_data::damage_type_ids::MOB_PROJECTILE;
use calcite_data::effect_ids::LEVITATION;
use calcite_data::{GameEvent, entity_type_id};
use calcite_physics::HitResult;

use super::data::SILENT;
use super::entity::{Behavior, Entity};
use super::flying::{LevelAirspace, PlayerMark, Strike, alive};
use super::members::Member;
use super::projectile::bullet::{self, Aim};
use super::projectile::{self, Airspace, Hit, Party, normalize, redirectable};
use super::tick::Effect;
use super::{Entities, create_entity, game_event_on, mob, projectile_land};
use crate::game::Game;
use crate::game::play::EffectInstance;
use crate::game::play::body::Footstep;
use crate::game::sounds::{HOSTILE, sound_id};

const SHULKER_BULLET: &str = "minecraft:shulker_bullet";
const DAMAGE: f32 = 4.0;
const LEVITATION_TICKS: i32 = 200;
const HIT_SOUND: &str = "minecraft:entity.shulker_bullet.hit";
const HURT_SOUND: &str = "minecraft:entity.shulker_bullet.hurt";
const HIT_PARTICLE: &str = "minecraft:explosion";
const HIT_PARTICLES: i32 = 2;
const HURT_PARTICLE: &str = "minecraft:crit";
const HURT_PARTICLES: i32 = 15;
const SPREAD: [f32; 3] = [0.2; 3];
const ENTITY_DAMAGE: &str = "minecraft:entity_damage";

fn aim_at(store: &Entities, players: &[PlayerMark], target: u128) -> Option<Aim> {
    if let Some(mark) = players.iter().find(|mark| mark.uuid == target) {
        let height = (mark.area.max[1] - mark.area.min[1]) as f32;
        return Some(Aim { active: mark.alive && !mark.spectator, position: mark.position, height });
    }
    let entity = store.get(store.entity_with_uuid(target)?)?;
    Some(Aim { active: alive(entity), position: entity.body.position, height: entity.size().height })
}

fn sound(entity: &Entity, name: &str) -> Option<Effect> {
    let step = Footstep { sound: sound_id(name).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
    (!entity.data.boolean(SILENT)).then_some(Effect::Sound(step, HOSTILE))
}

fn destroy(entity: &Entity, effects: &mut Vec<Effect>) {
    effects.push(Effect::Discard);
    effects.push(game_event_on(entity, GameEvent::named(ENTITY_DAMAGE), entity.body.position, None));
}

fn aim(entity: &Entity, store: &Entities, players: &[PlayerMark]) -> Option<Aim> {
    bullet::bullet_of(entity).and_then(|bullet| bullet.target).and_then(|target| aim_at(store, players, target))
}

pub fn fly(entity: &mut Entity, airspace: &LevelAirspace, (owner, party): (Option<u128>, Option<&Party<Member>>), store: &Entities, players: &[PlayerMark]) -> (Vec<Effect>, Hit<Member>) {
    let mut effects = Vec::new();
    let aim = aim(entity, store, players);
    let hit = bullet::fly(entity, airspace, (owner, party), aim.as_ref(), &mut effects);
    (effects, hit)
}

pub fn land(entity: &mut Entity, airspace: &LevelAirspace, owner: Option<u128>, (store, players): (&Entities, &[PlayerMark]), hit: Hit<Member>) -> Vec<Effect> {
    let mut effects = Vec::new();
    let aim = aim(entity, store, players);
    let Some(hit) = bullet::finish(entity, airspace, hit, aim.as_ref(), &mut effects) else {
        return effects;
    };
    let [dx, _, dz] = entity.body.delta;
    match &hit {
        HitResult::Entity(struck) => {
            if let Member::Entity(target) = struck.entity.target
                && redirectable(struck.entity.kind)
            {
                effects.push(Effect::MomentumDeflect(target, owner, normalize(entity.last_known_speed)));
            }
            let strike = Strike { target: struck.entity.target, damage_type: MOB_PROJECTILE.get(), amount: DAMAGE, owner, motion: [dx, dz], burn_ticks: None, weapon: None, from: None };
            effects.push(Effect::BulletStrike(Box::new(strike)));
        }
        HitResult::Block(block) => {
            effects.push(projectile::block_impact(entity, block));
            effects.push(Effect::particles(HIT_PARTICLE, entity.body.position, HIT_PARTICLES, SPREAD, 0.0));
            effects.extend(sound(entity, HIT_SOUND));
        }
        HitResult::Miss(_) => {}
    }
    effects.extend(projectile_land(entity, &hit, airspace.level()));
    destroy(entity, &mut effects);
    effects
}

pub fn is_bullet(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Projectile(projectile) if projectile.bullet.is_some())
}

pub fn hurt(entity: &Entity) -> Vec<Effect> {
    let mut effects: Vec<Effect> = sound(entity, HURT_SOUND).into_iter().collect();
    effects.push(Effect::particles(HURT_PARTICLE, entity.body.position, HURT_PARTICLES, SPREAD, 0.0));
    destroy(entity, &mut effects);
    effects
}

impl Game {
    pub(in crate::game) fn bullet_strike(&mut self, level: usize, bullet: i32, strike: &Strike) {
        let Some(source) = self.strike_source(level, bullet, strike) else {
            return;
        };
        if !self.hurt_member(level, strike.target, &source, strike.amount) {
            return;
        }
        self.post_attack_effects(level, strike.target, &source);
        let from = self.effect_source(level, bullet, strike.owner);
        let levitation = EffectInstance::new(LEVITATION, LEVITATION_TICKS, 0, false, true);
        self.add_member_effect(level, strike.target, levitation, Some(from));
    }

    pub(in crate::game) fn hurt_bullet(&mut self, level: usize, id: i32) -> Option<bool> {
        let entity = self.entities[level].get(id).filter(|entity| is_bullet(entity))?;
        let effects = hurt(entity);
        let position = entity.body.position;
        self.apply_entity_effects(level, id, position, effects);
        Some(true)
    }

    pub(in crate::game) fn shoot_shulker_bullet(&mut self, level: usize, shulker: i32, target: i32, center: [f64; 3]) {
        let Some(owner) = self.entities[level].get(shulker) else {
            return;
        };
        let owner_uuid = owner.uuid;
        let avoid = mob::shulker_attach_axis(owner);
        let Some((target_uuid, aim)) = self.bullet_aim(level, target) else {
            return;
        };
        let id = self.shared.next_entity_id();
        let Some(mut entity) = entity_type_id(SHULKER_BULLET).and_then(|kind| create_entity(kind, id)) else {
            return;
        };
        bullet::launch(&mut entity, &self.shared.world.levels[level], (owner_uuid, shulker), center, (target_uuid, &aim), avoid);
        self.spawn_entity(level, entity);
    }

    fn bullet_aim(&self, level: usize, target: i32) -> Option<(u128, Aim)> {
        if let Some(connection) = self.entities[level].player_connection(target) {
            let player = self.player(connection)?;
            let area = player.bounding_box(&self.shared);
            let aim = Aim { active: player.is_alive() && !player.is_spectator(), position: player.position(), height: (area.max[1] - area.min[1]) as f32 };
            return Some((player.uuid(), aim));
        }
        let entity = self.entities[level].get(target)?;
        Some((entity.uuid, Aim { active: alive(entity), position: entity.body.position, height: entity.size().height }))
    }
}
