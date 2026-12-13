use crate::outbox::Outbox;
use calcite_data::damage_type_ids::{MACE_SMASH, PLAYER_ATTACK};
use calcite_data::damage_type_id;
use calcite_items::{EquipmentSlot, ItemStack, Value};
use calcite_java::mth;
use calcite_protocol::Component;
use calcite_protocol::play::{self, SimpleParticles};

use super::enchanted::{DAMAGE, WeaponKnockback, weapon_reads_loot};
use super::enchanted_conditions::StruckVictim;
use super::mace::{DENSITY, is_mace, smash_bonus};
use super::enchanted_effects::Wielded;
use super::enchanted_hits::Weapon;
use super::entities::projectile::redirectable;
use super::entities::{Behavior, Member, attackable, bullets, crystal_blast, vehicle};
use super::entities::mob::{self, Place, health};
use super::play::item_use::SpinStrike;
use super::play::{Blow, DamageSource, PlayListener, Scores, Shoves, pushing};
use super::sounds::{PLAYERS, SoundEvent};
use super::sweeping::Sweep;
use super::{Game, Listener, send};
use crate::log;
use crate::messages::ConnectionId;

use crate::world::interaction::within_border;

const NON_LIVING_LIFT: f64 = 0.1;
pub(super) const ATTACK_BUFFER: f64 = 3.0;
pub(super) const ATTACK_TOLERANCE: i32 = 5;
const CRITICAL_MULTIPLIER: f32 = 1.5;
const SPRINT_KNOCKBACK: f32 = 0.5;
const CRIT_ANIMATION: u8 = 1;
const MAGIC_CRIT_ANIMATION: u8 = 2;
const INDICATOR_THRESHOLD: f32 = 2.0;
const INDICATOR_SPREAD: [f32; 3] = [0.1, 0.0, 0.1];
const INDICATOR_SPEED: f32 = 0.2;
const DAMAGE_INDICATOR: &str = "minecraft:damage_indicator";
const INVALID_TARGET: &str = "multiplayer.disconnect.invalid_entity_attacked";
const KNOCKBACK_SOUND: &str = "minecraft:entity.player.attack.knockback";
const CRIT_SOUND: &str = "minecraft:entity.player.attack.crit";
const STRONG_SOUND: &str = "minecraft:entity.player.attack.strong";
const WEAK_SOUND: &str = "minecraft:entity.player.attack.weak";
pub(super) const NO_DAMAGE_SOUND: &str = "minecraft:entity.player.attack.nodamage";
const DAMAGE_TYPE: &str = "minecraft:damage_type";

#[derive(Clone, Copy)]
struct WindUp {
    strength: f32,
    full_strength: bool,
    magic_boost: f32,
    unboosted: f32,
}

struct Swing<'w> {
    level: usize,
    position: [f64; 3],
    yaw: f32,
    damage: f32,
    full_strength: bool,
    sprint_knockback: bool,
    critical: bool,
    knockback: WeaponKnockback<'w>,
    magic_boost: f32,
    sweep: Option<Sweep>,
    damaging: bool,
}

fn item_damage_type(value: &Value) -> Option<usize> {
    match value {
        Value::Reference(id) => Some(*id as usize),
        Value::Named(name) => damage_type_id(name),
        Value::Choice(_, inner) | Value::Inline(inner) => item_damage_type(inner),
        _ => None,
    }
}

pub(super) fn swing_direction(yaw: f32) -> (f64, f64) {
    let radians = f64::from(yaw * mth::DEG_TO_RAD);
    (f64::from(mth::sin(radians)), f64::from(-mth::cos(radians)))
}

pub(super) fn weapon_damage_type(weapon: &ItemStack) -> Option<usize> {
    weapon.component(DAMAGE_TYPE).and_then(item_damage_type)
}

pub(super) fn attack_damage_type(weapon: &ItemStack, smash: bool, plain: usize) -> usize {
    match weapon_damage_type(weapon) {
        Some(kind) => kind,
        None if smash => MACE_SMASH.get(),
        None => plain,
    }
}

impl Game {
    pub(super) fn attack(&mut self, origin: ConnectionId, target: i32) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let level = player.level_index();
        let weapon = player.weapon();
        let eye = player.eye_position(&self.shared, true);
        let Some(entity) = self.entities[level].visible(target) else {
            if let Some(victim) = self.entities[level].player_connection(target) {
                self.attack_player(origin, victim, (&weapon, eye));
            } else if let Some(part) = self.entities[level].dragon_part(target) {
                self.attack_part(origin, &part, (&weapon, eye));
            }
            return;
        };
        if !within_border(&self.shared.world.levels[level].border, entity.body.block_position()) {
            return;
        }
        let area = entity.bounding_box();
        if !player.within_attack_range(&weapon, &area, eye, ATTACK_BUFFER) || PlayListener::pierces(&weapon) {
            return;
        }
        if matches!(entity.behavior, Behavior::Item(_) | Behavior::Orb(_)) || matches!(entity.behavior, Behavior::Arrow(_)) && !redirectable(entity.kind) && !attackable(entity) {
            self.kick_invalid_attacker(origin);
            return;
        }
        if player.cannot_attack_with(&weapon, ATTACK_TOLERANCE) {
            return;
        }
        let framed = matches!(entity.behavior, Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Cushion(_));
        let knotted = matches!(entity.behavior, Behavior::Knot(_));
        if mob::armor_stand(entity).is_some() && !player.may_interact(&self.shared, entity.body.block_position()) {
            return;
        }
        let base_damage = player.attack_damage();
        if knotted && self.attack_knot(origin, level, target) {
            return;
        }
        if framed && self.attack_hanging(origin, level, target) {
            return;
        }
        self.player_attack(origin, target, (&weapon, EquipmentSlot::MainHand, base_damage));
    }

    pub(super) fn hurts_living(&self, level: usize, target: i32, living: bool) -> bool {
        living || self.entities[level].part_owner(target).is_some()
    }

    pub(super) fn cannot_attack(&mut self, origin: ConnectionId, level: usize, target: i32) -> bool {
        self.entities[level].get(target).is_some_and(|entity| !attackable(entity)) || self.skip_attack_interaction(origin, level, target)
    }

    pub(super) fn kick_invalid_attacker(&mut self, origin: ConnectionId) {
        let Some(name) = self.player(origin).map(|player| player.profile.name.clone()) else {
            return;
        };
        self.disconnect(origin, Component::translatable(INVALID_TARGET, Vec::new()));
        log::warn(&format!("Player {name} tried to attack an invalid entity"));
    }

    fn wind_up(&mut self, origin: ConnectionId, victim: Member, (weapon, base_damage): (&ItemStack, f32), source: &DamageSource) -> Option<WindUp> {
        let level = self.player(origin)?.level_index();
        let reads = weapon_reads_loot(weapon, &[DAMAGE]);
        let enchanted_damage = self.with_struck(level, victim, (source, reads), |struck: &StruckVictim, random| struck.weapon_value(random, (weapon, DAMAGE), base_damage))?;
        let player = self.player_mut(origin)?;
        let strength = player.attack_strength_scale();
        let wind = WindUp { strength, full_strength: player.full_strength(), magic_boost: strength * (enchanted_damage - base_damage), unboosted: base_damage * player.base_damage_scale() };
        player.on_attack();
        Some(wind)
    }

    fn player_swing<'w>(&mut self, origin: ConnectionId, (victim, living_target): (Member, bool), weapon: &'w ItemStack, (source, smash): (&DamageSource, bool), wind: &WindUp) -> Option<Swing<'w>> {
        let height = self.player(origin)?.dimensions(&self.shared).height;
        let can_critical_attack = self.can_critical_attack(origin, wind.full_strength);
        let attacker = self.player(origin)?;
        let (level, fall_distance, sprinting) = (attacker.level_index(), attacker.fall_distance(), attacker.sprinting());
        let WindUp { strength, full_strength, magic_boost, unboosted } = *wind;
        let damaging = unboosted > 0.0 || magic_boost > 0.0;
        let smashed = match smash && damaging {
            true => Some(self.with_struck(level, victim, (source, weapon_reads_loot(weapon, &[DENSITY])), |struck: &StruckVictim, random| smash_bonus(weapon, fall_distance, (struck, random)))?),
            false => None,
        };
        let player = self.player_mut(origin)?;
        let scale_damage = smashed.map_or(unboosted, |bonus| unboosted + bonus);
        let critical = can_critical_attack && living_target;
        let sprint_knockback = sprinting && full_strength;
        let sweeps = full_strength && !critical && !sprint_knockback && player.sweeps();
        let sweep = sweeps.then(|| Sweep {
            attacker: Member::Player(origin),
            level: player.level_index(),
            position: player.position(),
            mid_height: player.position()[1] + f64::from(height) * 0.5,
            yaw: player.rotation()[0],
            damage: 1.0 + player.sweeping_damage_ratio() * scale_damage,
            strength,
        });
        Some(Swing {
            level: player.level_index(),
            position: player.position(),
            yaw: player.rotation()[0],
            damage: if critical { scale_damage * CRITICAL_MULTIPLIER } else { scale_damage } + magic_boost,
            full_strength,
            sprint_knockback,
            critical,
            knockback: player.weapon_knockback(weapon, if sprint_knockback { SPRINT_KNOCKBACK } else { 0.0 }),
            magic_boost,
            sweep,
            damaging,
        })
    }

    pub(super) fn spin_attack(&mut self, origin: ConnectionId, strike: &SpinStrike) {
        let weapon = match &strike.weapon {
            Some(weapon) => weapon.clone(),
            None => return,
        };
        self.player_attack(origin, strike.target, (&weapon, strike.slot, strike.damage));
    }

    pub(super) fn player_attack(&mut self, origin: ConnectionId, target: i32, (weapon, slot, base_damage): (&ItemStack, EquipmentSlot, f32)) {
        let Some(level) = self.player(origin).map(PlayListener::level_index) else {
            return;
        };
        if self.cannot_attack(origin, level, target) {
            return;
        }
        let Some((victim, living)) = self.attack_victim(level, target) else {
            return;
        };
        let Some(culprit) = self.player(origin).map(|player| player.culprit(&self.scoreboard).wielding(weapon).aimed(player.aim(&self.shared))) else {
            return;
        };
        let smash = is_mace(weapon) && self.player(origin).is_some_and(PlayListener::can_smash);
        let source = DamageSource {
            kind: attack_damage_type(weapon, smash, PLAYER_ATTACK.get()),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let Some(wind) = self.wind_up(origin, victim, (weapon, base_damage), &source) else {
            return;
        };
        if self.deflect_by_attack(origin, target) {
            if let Some(position) = self.player(origin).map(|player| player.position()) {
                self.attack_sound(level, position, NO_DAMAGE_SOUND);
            }
            return;
        }
        let Some(swing) = self.player_swing(origin, (victim, living), weapon, (&source, smash), &wind) else {
            return;
        };
        if swing.damaging {
            self.land_swing(origin, (level, target, victim, living), (weapon, slot), (&source, &swing));
        }
        self.post_piercing_attack(level, Member::Player(origin));
    }

    fn attack_victim(&self, level: usize, target: i32) -> Option<(Member, bool)> {
        let store = &self.entities[level];
        if let Some(owner) = store.part_owner(target) {
            return store.get(owner).map(|_| (Member::Entity(target), false));
        }
        match store.member(target)? {
            Member::Player(connection) => Some((Member::Player(connection), true)),
            Member::Entity(_) => store.get(target).map(|entity| (Member::Entity(target), matches!(entity.behavior, Behavior::Mob(_)))),
        }
    }

    fn land_swing(&mut self, origin: ConnectionId, (level, target, victim, living): (usize, i32, Member, bool), (weapon, slot): (&ItemStack, EquipmentSlot), (source, swing): (&DamageSource, &Swing)) {
        if swing.sprint_knockback {
            self.attack_sound(level, swing.position, KNOCKBACK_SOUND);
        }
        let shoves = Shoves { push: None, weapon: Some(swing.knockback), direction: swing_direction(swing.yaw) };
        let blow = match victim {
            Member::Player(connection) => self.player_suffers(connection, |player, arena| player.take_blow(source, swing.damage, (&shoves, false), arena)),
            Member::Entity(_) => self.strike_attacked(level, target, (source, swing.damage), &shoves, living),
        };
        let Some(blow) = blow else {
            return;
        };
        if !blow.hurt {
            self.attack_sound(level, swing.position, NO_DAMAGE_SOUND);
            return;
        }
        if blow.pushes > 0 {
            let settings = self.shared.settings.play.clone();
            if let Some(player) = self.player_mut(origin) {
                player.slow_after_knockback(&settings);
            }
        }
        if let Some(sweep) = &swing.sweep {
            self.sweep_attack((victim, blow.area), weapon, (sweep, source));
        }
        self.attack_visuals(origin, target, swing);
        if let Some(player) = self.player_mut(origin) {
            player.remember_hurt_mob(living.then_some(target));
        }
        let wears = self.hurts_living(level, target, living);
        self.item_attack_interaction(origin, (level, victim, wears), (weapon, slot), (source, true));
        self.finish_hit(origin, living.then_some(blow.dealt));
        if living && blow.dealt > INDICATOR_THRESHOLD {
            self.damage_indicator(level, [blow.position[0], blow.position[1] + f64::from(blow.height) * 0.5, blow.position[2]], blow.dealt);
        }
    }

    pub(super) fn strike_attacked(&mut self, level: usize, target: i32, (source, damage): (&DamageSource, f32), shoves: &Shoves, living: bool) -> Option<Blow> {
        if let Some(part) = self.entities[level].dragon_part(target) {
            let mut blow = self.strike_part(level, &part, source, damage);
            if blow.hurt {
                blow.pushes = pushing(&self.with_struck(level, Member::Entity(target), (source, shoves.reads_loot()), |struck, random| shoves.resolve(struck, random)).unwrap_or_default());
            }
            return Some(blow);
        }
        let mut entity = self.take_related(level, target)?;
        let controlled = self.controlled(level, &entity);
        let living_health = |entity: &super::entities::Entity| if living { health(&entity.data) } else { 0.0 };
        let old_health = living_health(&entity);
        let mut effects = Vec::new();
        let hurt = match entity.behavior {
            Behavior::Mob(_) => mob::hurt(&mut entity, source, damage, &Place { world: &self.shared.world, level, store: Some(&self.entities[level]) }, &mut effects),
            Behavior::Boat(_) | Behavior::Minecart(_) => vehicle::hurt(&mut entity, source, damage, &self.vehicle_hurt(), &mut effects),
            _ if bullets::is_bullet(&entity) => {
                effects.extend(bullets::hurt(&entity));
                true
            }
            _ => entity.hurt_object(source, damage),
        };
        let blast = if hurt { crystal_blast(&entity, source) } else { None };
        let removed = entity.removed && !matches!(entity.behavior, Behavior::Mob(_) | Behavior::Boat(_) | Behavior::Minecart(_));
        let shoves = match hurt {
            true => shoves.resolve(&StruckVictim::of_entity(&entity, &self.shared.world.levels[level], source, shoves.reads_loot()), &mut entity.random),
            false => Vec::new(),
        };
        for shove in &shoves {
            if shove.power > 0.0 {
                let (x, z) = shove.direction;
                if let Behavior::Mob(_) = &entity.behavior {
                    mob::knock_back(&mut entity, source, (f64::from(shove.power), x, z), (damage, shove.from_effect), &mut effects);
                } else {
                    entity.push([f64::from(-(x as f32) * shove.power), NON_LIVING_LIFT, f64::from(-(z as f32) * shove.power)]);
                }
            }
            controlled.sync(&mut entity, &mut effects);
        }
        let blow = Blow {
            hurt,
            position: entity.body.position,
            height: entity.size().height,
            dealt: old_health - living_health(&entity),
            area: entity.bounding_box(),
            pushes: pushing(&shoves),
        };
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, target, position, effects);
        if removed {
            self.discard_hurt(level, target, blast, source);
        }
        Some(blow)
    }

    fn attack_visuals(&mut self, origin: ConnectionId, target: i32, swing: &Swing) {
        if swing.critical {
            self.attack_sound(swing.level, swing.position, CRIT_SOUND);
            self.to_trackers_and_self(origin, &play::animate(target, CRIT_ANIMATION));
        } else if swing.sweep.is_none() {
            let sound = if swing.full_strength { STRONG_SOUND } else { WEAK_SOUND };
            self.attack_sound(swing.level, swing.position, sound);
        }
        if swing.magic_boost > 0.0 {
            self.to_trackers_and_self(origin, &play::animate(target, MAGIC_CRIT_ANIMATION));
        }
    }

    pub(super) fn item_attack_interaction(&mut self, origin: ConnectionId, (level, victim, living): (usize, Member, bool), (weapon, slot): (&ItemStack, EquipmentSlot), (source, apply_to_target): (&DamageSource, bool)) {
        if living && is_mace(weapon) && self.player(origin).is_some_and(PlayListener::can_smash)
            && let Some(smasher) = self.player_smasher(origin)
        {
            self.mace_smash(level, &smasher, victim);
        }
        let wear = if living { self.with_scores(origin, |player, commands, scores| player.hurt_enemy(weapon, commands, scores)).flatten() } else { None };
        if apply_to_target {
            self.post_attack_with_item(level, victim, source, Some(Weapon::Held(weapon)), false);
        }
        if wear.is_some() && is_mace(weapon) && self.player(origin).is_some_and(PlayListener::can_smash)
            && let Some(player) = self.player_mut(origin)
        {
            player.reset_fall_distance();
        }
        if let Some(wear) = wear {
            self.wear_wielded(level, Wielded { owner: Member::Player(origin), slot }, wear);
        }
    }

    fn with_scores<T>(&mut self, origin: ConnectionId, act: impl FnOnce(&mut PlayListener, &Outbox, &mut Scores) -> T) -> Option<T> {
        let mut others = Vec::new();
        let Game { peers, scoreboard, .. } = self;
        let result = if let Some(peer) = peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: scoreboard, to_others: &mut others };
            Some(act(player, &peer.commands, &mut scores))
        } else {
            None
        };
        self.broadcast_from(origin, &others);
        result
    }

    pub(super) fn finish_hit(&mut self, origin: ConnectionId, dealt: Option<f32>) {
        self.with_scores(origin, |player, commands, scores| player.finish_hit(dealt, commands, scores));
    }

    pub(super) fn attack_sound(&self, level: usize, position: [f64; 3], name: &'static str) {
        self.play_sound(level, &SoundEvent { name, source: PLAYERS }, position, 1.0, 1.0);
    }

    pub(super) fn damage_indicator(&self, level: usize, position: [f64; 3], dealt: f32) {
        let particle = calcite_data::particle_id(DAMAGE_INDICATOR);
        let particles = SimpleParticles {
            particle,
            position,
            spread: INDICATOR_SPREAD,
            speed: [INDICATOR_SPEED; 3],
            count: (f64::from(dealt) * 0.5) as i32,
        };
        self.send_nearby_particles(level, position, &particles);
    }

    pub(super) fn to_trackers_and_self(&self, origin: ConnectionId, packet: &[u8]) {
        if let Some(peer) = self.peers.get(&origin) {
            send(&peer.commands, packet.to_vec());
        }
        if let Some(player) = self.player(origin) {
            let level = player.level_index();
            let id = player.entity_id();
            self.send_to_entity_trackers(level, id, packet);
        }
    }
}
