use calcite_math::JavaFloat;
use calcite_data::damage_type_ids::ARROW;
use calcite_data::game_rule_ids::PVP;
use calcite_data::entity_data_ids::LIVING_ENTITY_DATA_ARROW_COUNT_ID;
use calcite_data::attribute_ids::KNOCKBACK_RESISTANCE;
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use calcite_physics::BlockHitResult;

use super::arrow::{self, ArrowKind, Flight, Pickup, finish_tick, hit_sound, is_crit};
use super::projectile::{deflect_back, deflected, redirectable};
use super::projectile::Struck as Strike;
use super::data::SILENT;
use super::entity::{Behavior, Entity};
use super::flying::{PlayerMark, arrow_flight_airspace};
use super::members::Member;
use super::tick::Effect;
use super::Entities;
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::enchanted::{DAMAGE, KNOCKBACK, weapon_reads_loot};
use crate::game::enchanted_hits::Weapon;
use calcite_items::ItemStack;
use crate::game::explosion::Source;
use crate::game::play::{Culprit, DamageSource, EffectInstance, INFINITE, PlayListener, effect_id};
use crate::game::send;
use crate::world::World;
use crate::world::loot_world::damage_allowed;
use crate::world::game_events::Context as GameContext;
use super::{PROJECTILE_LAND, vibration_source};
use calcite_data::GameEvent;

const MAX_DAMAGE: f64 = 2.147_483_647e9;
const FIRE_SECONDS: i32 = 5;
const TICKS_PER_SECOND: i32 = 20;
const REVERSE_POWER: f64 = 0.2;
const STOPPED: f64 = 1.0e-7;
const DROP_LIFT: f64 = 0.1;
const KNOCKBACK_SCALE: f64 = 0.6;
const KNOCKBACK_LIFT: f64 = 0.1;
const ARROW_HIT_PLAYER: u8 = 6;
const GLOWING: &str = "minecraft:glowing";

pub struct ArrowStrike {
    pub hits: Vec<(Strike<Member>, [f64; 3])>,
    pub block_hit: Box<BlockHitResult>,
}

fn strikes(flight: Flight<Member>, entity: &mut Entity, (world, index): (&mut World, usize), effects: &mut Vec<Effect>) -> Option<ArrowStrike> {
    match flight {
        Flight::Lodged => None,
        Flight::Flew => {
            finish_tick(entity, &world.levels[index], effects);
            None
        }
        Flight::Struck(hits, block_hit) => Some(ArrowStrike { hits: hits.into_iter().map(|hit| (hit.struck, hit.location)).collect(), block_hit }),
        Flight::Portal(hits, block_hit) => {
            entity.handle_portal(world, index, effects);
            if entity.removed {
                return None;
            }
            match hits {
                Some(hits) => strikes(Flight::Struck(hits, block_hit), entity, (world, index), effects),
                None => {
                    arrow::hit_block(entity, &block_hit, &world.levels[index], effects);
                    strikes(Flight::Flew, entity, (world, index), effects)
                }
            }
        }
    }
}

pub struct Shooter {
    pub team: Option<(String, bool)>,
}

fn passed_through(entity: &Entity, players: &[PlayerMark], shooter: Option<&Shooter>, pvp: bool) -> Vec<Member> {
    let mut passed = arrow::state_of(entity).pierced.clone();
    let Some(shooter) = shooter else {
        return passed;
    };
    let team = shooter.team.as_ref().map(|(name, friendly_fire)| (name.as_str(), *friendly_fire));
    let unharmable = players.iter().filter(|mark| !pvp || !damage_allowed(team, mark.team.as_ref().map(|(name, _)| name.as_str())));
    passed.extend(unharmable.map(|mark| Member::Player(mark.connection)));
    passed
}

pub fn tick(entity: &mut Entity, store: &Entities, (world, index): (&mut World, usize), (players, shooter): (&[PlayerMark], Option<&Shooter>)) -> Vec<Effect> {
    let mut effects = Vec::new();
    let pvp = world.rules.boolean(PVP);
    let flight = {
        let airspace = arrow_flight_airspace((world, index), store, players);
        let owner = arrow::state_of(entity).owner;
        let party = owner.and_then(|owner| airspace.party(owner));
        let pierced = passed_through(entity, players, shooter, pvp);
        if arrow::state_of(entity).kind == ArrowKind::Trident {
            let anchor = owner.and_then(|owner| airspace.anchor(owner));
            if !arrow::returns(entity, anchor.as_ref(), &mut effects) {
                return effects;
            }
        }
        arrow::tick(entity, &airspace, party.as_ref(), &pierced, &mut effects)
    };
    if let Some(strike) = strikes(flight, entity, (world, index), &mut effects) {
        effects.push(Effect::ArrowStrike(Box::new(strike)));
    }
    effects.extend(arrow::wear_off_potion(entity));
    effects
}

fn resume(entity: &mut Entity, store: &Entities, (world, index): (&mut World, usize), (players, shooter): (&[PlayerMark], Option<&Shooter>), block_hit: BlockHitResult) -> (Option<ArrowStrike>, Vec<Effect>) {
    let mut effects = Vec::new();
    let pvp = world.rules.boolean(PVP);
    let flight = {
        let airspace = arrow_flight_airspace((world, index), store, players);
        let owner = arrow::state_of(entity).owner;
        let party = owner.and_then(|owner| airspace.party(owner));
        let pierced = passed_through(entity, players, shooter, pvp);
        arrow::step(entity, &airspace, party.as_ref(), &pierced, block_hit, &mut effects)
    };
    (strikes(flight, entity, (world, index), &mut effects), effects)
}

fn arrow_damage(entity: &Entity, base: f64) -> i32 {
    let speed = f64::from(entity.body.delta.iter().map(|axis| axis * axis).sum::<f64>().sqrt() as f32);
    calcite_java::mth::ceil_double((speed * base).java_clamp(0.0, MAX_DAMAGE))
}

fn scaled(mut effect: EffectInstance, scale: f32) -> EffectInstance {
    if effect.duration != INFINITE && effect.duration != 0 {
        effect.duration = ((effect.duration as f32 * scale).floor() as i32).max(1);
    }
    effect
}

fn hurt_effects(entity: &Entity) -> Vec<EffectInstance> {
    let state = arrow::state_of(entity);
    match state.kind {
        ArrowKind::Spectral => effect_id(GLOWING).map(|glowing| vec![EffectInstance::new(glowing, state.glowing_duration, 0, false, true)]).unwrap_or_default(),
        ArrowKind::Arrow => {
            let scale = state.item.potion_duration_scale();
            let Some(contents) = state.item.potion_contents() else {
                return Vec::new();
            };
            super::projectile::brew(Some(contents)).effects.into_iter().map(|effect| scaled(effect, scale)).collect()
        }
        ArrowKind::Trident => Vec::new(),
    }
}

impl Game {
    pub(in crate::game) fn strike_with_arrow(&mut self, level: usize, id: i32, mut strike: ArrowStrike) {
        loop {
            let mut bounced = false;
            for (hit, location) in &strike.hits {
                let deflection = self.entities[level].get_mut(id).and_then(|entity| deflected(entity, hit).map(|effects| (entity.body.position, effects)));
                if let Some((position, effects)) = deflection {
                    self.apply_entity_effects(level, id, position, effects);
                    bounced = true;
                    break;
                }
                let source = self.entities[level].get(id).map(vibration_source);
                if let (Member::Entity(target), true) = (hit.target, redirectable(hit.kind)) {
                    let owner = self.entities[level].get(id).and_then(|entity| arrow::state_of(entity).owner);
                    self.redirect_projectile(level, target, owner);
                }
                self.strike_one(level, id, hit);
                if let Some(source) = source {
                    let landed = self.with_online_player(GameContext::of(Some(source), None));
                    self.shared.world.levels[level].game_event(GameEvent::named(PROJECTILE_LAND), *location, landed);
                }
                if self.entities[level].get(id).is_none_or(|entity| entity.removed) {
                    return;
                }
            }
            let Some(mut entity) = self.entities[level].take(id) else {
                return;
            };
            entity.body.needs_sync = true;
            let marks = self.player_marks(level);
            let shooter = self.arrow_shooter(&entity);
            let (next, effects) = if !bounced && arrow::pierce_level(&entity.data) > 0 {
                resume(&mut entity, &self.entities[level], (&mut self.shared.world, level), (&marks, shooter.as_ref()), *strike.block_hit)
            } else {
                let mut effects = Vec::new();
                finish_tick(&mut entity, &self.shared.world.levels[level], &mut effects);
                (None, effects)
            };
            let position = entity.body.position;
            self.entities[level].restore(entity);
            self.apply_entity_effects(level, id, position, effects);
            match next {
                Some(next) => strike = next,
                None => return,
            }
        }
    }

    fn strike_one(&mut self, level: usize, id: i32, strike: &Strike<Member>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        if arrow::state_of(entity).kind == ArrowKind::Trident {
            self.strike_with_trident(level, id, strike);
            return;
        }
        let pierce = arrow::pierce_level(&entity.data);
        let burning = entity.fire_ticks > 0;
        let owner = arrow::state_of(entity).owner;
        let silent = entity.data.boolean(SILENT);
        let motion = [entity.body.delta[0], entity.body.delta[2]];
        let full_motion = entity.body.delta;
        let (weapon, base_damage) = (arrow::state_of(entity).weapon.clone(), arrow::state_of(entity).base_damage);
        let effects = hurt_effects(entity);
        let direct = Source::of(entity);
        let mut source = DamageSource::of(ARROW.get());
        source.direct = Some(Culprit { pierces: pierce > 0, ..self.source_culprit(&direct) });
        source.causing = owner.and_then(|owner| self.culprit_of(level, owner)).or_else(|| source.direct.clone());
        source.projectile_motion = Some(motion);
        source.burning_arrow = burning.then_some(full_motion);
        let base = match &weapon {
            Some(weapon) => {
                let reads = weapon_reads_loot(weapon, &[DAMAGE]);
                let enchanted = self.with_struck(level, strike.target, (&source, reads), |struck, random| struck.weapon_value(random, (weapon, DAMAGE), base_damage as f32));
                f64::from(enchanted.unwrap_or(base_damage as f32))
            }
            None => base_damage,
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let mut damage = arrow_damage(entity, base);
        if pierce > 0 {
            let pierced = &mut arrow::state(entity).pierced;
            if pierced.len() > usize::from(pierce) {
                self.discard_entity(level, id);
                return;
            }
            pierced.push(strike.target);
        }
        if is_crit(&entity.data) {
            let bonus = i64::from(entity.random.next_int_bounded(damage / 2 + 2));
            damage = (bonus + i64::from(damage)).min(i64::from(i32::MAX)) as i32;
        }
        self.remember_shot(level, owner, strike.target);
        let fire_before = self.member_fire(level, strike.target);
        if burning {
            self.ignite_member(level, strike.target, FIRE_SECONDS * TICKS_PER_SECOND);
        }
        if self.hurt_member(level, strike.target, &source, damage as f32) {
            let effect_source = self.effect_source(level, id, owner);
            let fired = weapon.as_ref().map(|weapon| Weapon::Fired(weapon, id));
            self.after_arrow_hurt(level, strike.target, (pierce == 0, motion), (effects, effect_source), (&source, fired));
            self.signal_arrow_hit(level, strike.target, owner, silent);
            let weapon = self.entities[level].get(id).and_then(|entity| arrow::state_of(entity).weapon.clone());
            self.award_arrow_kills(level, id, strike.target, (owner, weapon.as_ref()));
            if let Some(entity) = self.entities[level].get_mut(id) {
                let sound = arrow::state_of(entity).hit_sound.clone();
                let mut sounds = Vec::new();
                hit_sound(entity, &sound, &mut sounds);
                if pierce == 0 {
                    sounds.push(Effect::Discard);
                }
                let position = entity.body.position;
                self.apply_entity_effects(level, id, position, sounds);
            }
            return;
        }
        if !self.receives_side_effects(level, strike.target, false) {
            return;
        }
        self.set_member_fire(level, strike.target, fire_before);
        self.bounce_arrow(level, id);
    }

    fn after_arrow_hurt(
        &mut self,
        level: usize,
        target: Member,
        (counts, motion): (bool, [f64; 2]),
        (effects, effect_source): (Vec<EffectInstance>, Target),
        (source, weapon): (&DamageSource, Option<Weapon>),
    ) {
        match target {
            Member::Player(connection) => {
                if counts && let Some(player) = self.player_mut(connection) {
                    player.stick_arrow();
                }
            }
            Member::Entity(victim) => {
                let living = self.entities[level].get(victim).is_some_and(|entity| matches!(entity.behavior, Behavior::Mob(_)));
                if !living {
                    return;
                }
                if counts && let Some(entity) = self.entities[level].get_mut(victim) {
                    let count = entity.data.int(LIVING_ENTITY_DATA_ARROW_COUNT_ID);
                    entity.data.set(LIVING_ENTITY_DATA_ARROW_COUNT_ID, EntityValue::Int(count + 1));
                }
            }
        }
        let stack = weapon.as_ref().map(|weapon| match weapon {
            Weapon::Held(stack) | Weapon::Fired(stack, _) => *stack,
        });
        self.knock_back_by_arrow(level, target, motion, (source, stack));
        self.post_attack_with_item(level, target, source, weapon, false);
        for effect in effects {
            self.add_member_effect(level, target, effect, Some(effect_source));
        }
    }

    pub(super) fn knock_back_by_arrow(&mut self, level: usize, target: Member, motion: [f64; 2], (source, weapon): (&DamageSource, Option<&ItemStack>)) {
        let resistance = match target {
            Member::Player(connection) => self.player(connection).map(|player| player.attributes().value(KNOCKBACK_RESISTANCE)),
            Member::Entity(id) => self.entities[level].get(id).and_then(|entity| match &entity.behavior {
                Behavior::Mob(mob) => Some(mob.living.attributes.value(KNOCKBACK_RESISTANCE)),
                _ => None,
            }),
        };
        let (Some(resistance), Some(weapon)) = (resistance, weapon) else {
            return;
        };
        let reads = weapon_reads_loot(weapon, &[KNOCKBACK]);
        let knockback = self.with_struck(level, target, (source, reads), |struck, random| f64::from(struck.weapon_value(random, (weapon, KNOCKBACK), 0.0)));
        let scale = knockback.unwrap_or(0.0) * KNOCKBACK_SCALE * (1.0 - resistance).max(0.0);
        let length = (motion[0] * motion[0] + motion[1] * motion[1]).sqrt();
        if scale <= 0.0 || length < f64::from(1.0e-5_f32) {
            return;
        }
        let push = [motion[0] / length * scale, KNOCKBACK_LIFT, motion[1] / length * scale];
        match target {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.push(push);
                }
            }
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.push(push);
                }
            }
        }
    }

    fn signal_arrow_hit(&mut self, level: usize, target: Member, owner: Option<u128>, silent: bool) {
        let Member::Player(victim) = target else {
            return;
        };
        let Some(owner) = owner.filter(|_| !silent) else {
            return;
        };
        let shooter = self.in_game().find(|(_, player)| player.level_index() == level && player.uuid() == owner).map(|(connection, _)| connection);
        if let Some(shooter) = shooter.filter(|shooter| *shooter != victim) {
            send(&self.peers[&shooter].commands, play::game_event(ARROW_HIT_PLAYER, 0.0));
        }
    }

    pub(super) fn receives_side_effects(&self, level: usize, member: Member, was_hurt: bool) -> bool {
        match member {
            Member::Entity(id) => self.entities[level].get(id).is_none_or(|entity| super::mob::projectile_receives_side_effects(entity, was_hurt)),
            Member::Player(_) => true,
        }
    }

    pub(in crate::game) fn member_fire(&self, level: usize, member: Member) -> Option<i32> {
        match member {
            Member::Entity(id) => self.entities[level].get(id).map(|entity| entity.fire_ticks),
            Member::Player(connection) => self.player(connection).map(PlayListener::remaining_fire_ticks),
        }
    }

    pub(in crate::game) fn set_member_fire(&mut self, level: usize, member: Member, fire: Option<i32>) {
        let Some(fire) = fire else {
            return;
        };
        match member {
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.fire_ticks = fire;
                }
            }
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.set_remaining_fire_ticks(fire);
                }
            }
        }
    }

    pub(in crate::game) fn ignite_member(&mut self, level: usize, member: Member, ticks: i32) {
        match member {
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    super::mob::ignite(entity, ticks);
                }
            }
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.ignite_for_ticks(ticks);
                }
            }
        }
    }

    fn bounce_arrow(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        deflect_back(entity, [REVERSE_POWER; 3]);
        let stopped = entity.body.delta.iter().map(|axis| axis * axis).sum::<f64>() < STOPPED;
        if !stopped {
            return;
        }
        let state = arrow::state_of(entity);
        let drop = (state.pickup == Pickup::Allowed).then(|| state.item.clone());
        let [x, y, z] = entity.body.position;
        if let Some(stack) = drop {
            self.spawn_at_location(level, stack, [x, y + DROP_LIFT, z]);
        }
        self.discard_entity(level, id);
    }
}
