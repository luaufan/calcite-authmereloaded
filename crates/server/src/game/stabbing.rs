use calcite_data::damage_type_ids::PLAYER_ATTACK;
use calcite_items::{EquipmentSlot, ItemStack, Value};
use calcite_protocol::play;

use super::attacking::{NO_DAMAGE_SOUND, attack_damage_type, swing_direction};
use super::mace::is_mace;
use super::enchanted::{DAMAGE, weapon_reads_loot};
use super::enchanted_conditions::StruckVictim;
use super::entities::mob::{self, Place, health};
use super::entities::{Behavior, Effect, Entity, Member, vehicle};
use super::play::{ATTACK_ANIMATION, Blow, DamageSource, HeldSound, MAIN_HAND, Shove, Shoves, animation_of, held_sound, pushing};
use super::sounds::PLAYERS;
use super::Game;
use crate::messages::ConnectionId;

const PIERCING_WEAPON: &str = "minecraft:piercing_weapon";
const STAB_KNOCKBACK: f32 = 0.4;
const PUSH_LIFT: f64 = 0.1;
const MAGIC_CRIT_ANIMATION: u8 = 2;
const INDICATOR_THRESHOLD: f32 = 2.0;

pub(super) struct Thrust<'a> {
    pub weapon: &'a ItemStack,
    pub slot: EquipmentSlot,
    pub base_damage: f32,
    pub damages: bool,
    pub knocks_back: bool,
    pub dismounts: bool,
}

struct Piercing {
    knockback: bool,
    dismounts: bool,
    sound: Option<HeldSound>,
    hit_sound: Option<HeldSound>,
}

fn sound_of(value: &Value) -> Option<HeldSound> {
    calcite_items::optional_sound(value).map(held_sound)
}

fn piercing(weapon: &ItemStack) -> Option<Piercing> {
    let Value::Record(fields) = weapon.component(PIERCING_WEAPON)? else {
        return None;
    };
    let [Value::Bool(knockback), Value::Bool(dismounts), sound, hit_sound] = fields.as_slice() else {
        return None;
    };
    Some(Piercing { knockback: *knockback, dismounts: *dismounts, sound: sound_of(sound), hit_sound: sound_of(hit_sound) })
}

fn extra_knockback(entity: &mut Entity, shove: &Shove, (source, damage): (&DamageSource, f32), pushes_objects: bool, effects: &mut Vec<Effect>) {
    if shove.power <= 0.0 {
        return;
    }
    let (sin, minus_cos) = shove.direction;
    let amount = f64::from(shove.power);
    match &entity.behavior {
        Behavior::Mob(_) => mob::knock_back(entity, source, (amount, sin, minus_cos), (damage, shove.from_effect), effects),
        _ if pushes_objects => entity.push([-sin * amount, PUSH_LIFT, -minus_cos * amount]),
        _ => {}
    }
}

impl Game {
    pub(super) fn stab(&mut self, origin: ConnectionId) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let weapon = player.weapon();
        let Some(piercing) = piercing(&weapon) else {
            return;
        };
        let damage = player.attack_damage();
        let animation = animation_of(&weapon, ATTACK_ANIMATION);
        let mut hit = false;
        for target in self.stab_targets(origin, &weapon) {
            let thrust = Thrust { weapon: &weapon, slot: EquipmentSlot::MainHand, base_damage: damage, damages: true, knocks_back: piercing.knockback, dismounts: piercing.dismounts };
            hit |= self.stab_attack(origin, target, &thrust);
        }
        let Some(player) = self.player_mut(origin) else {
            return;
        };
        let level = player.level_index();
        player.on_attack();
        self.post_piercing_attack(level, Member::Player(origin));
        let Some(player) = self.player(origin) else {
            return;
        };
        let (level, position) = (player.level_index(), player.position());
        if hit && let Some(sound) = &piercing.hit_sound {
            self.play_held(level, sound, PLAYERS, position, (1.0, 1.0), None);
        }
        if let Some(sound) = &piercing.sound {
            self.play_held(level, sound, PLAYERS, position, (1.0, 1.0), Some(origin));
        }
        if let Some(commands) = self.peers.get(&origin).map(|peer| peer.commands.clone())
            && let Some(player) = self.player_mut(origin)
        {
            player.swing_to(&commands, MAIN_HAND, animation, false);
        }
        self.flush_signals(origin);
    }

    pub(super) fn stab_targets(&self, origin: ConnectionId, weapon: &ItemStack) -> Vec<Member> {
        self.player_lance(origin, weapon).map_or_else(Vec::new, |lance| self.lance_targets(&lance))
    }

    pub(super) fn stab_attack(&mut self, origin: ConnectionId, target: Member, thrust: &Thrust) -> bool {
        let Thrust { weapon, slot, base_damage, damages, knocks_back, dismounts } = *thrust;
        let Some(player) = self.player(origin) else {
            return false;
        };
        let level = player.level_index();
        if let Member::Entity(id) = target
            && self.cannot_attack(origin, level, id)
        {
            return false;
        }
        let Some(player) = self.player(origin) else {
            return false;
        };
        let (living, target_id) = match target {
            Member::Player(connection) => match self.player(connection) {
                Some(victim) => (true, victim.entity_id()),
                None => return false,
            },
            Member::Entity(id) => match self.stabbed_living(level, id) {
                Some(living) => (living, id),
                None => return false,
            },
        };
        let culprit = player.culprit(&self.scoreboard).aimed(player.aim(&self.shared));
        let smash = is_mace(weapon) && player.can_smash();
        let source = DamageSource { kind: attack_damage_type(weapon, smash, PLAYER_ATTACK.get()), causing: Some(culprit.clone()), direct: Some(culprit), position: None, projectile_motion: None, burning_arrow: None };
        let reads = weapon_reads_loot(weapon, &[DAMAGE]);
        let Some(enchanted_damage) = self.with_struck(level, target, (&source, reads), |struck, random| struck.weapon_value(random, (weapon, DAMAGE), base_damage)) else {
            return false;
        };
        let Some(player) = self.player(origin) else {
            return false;
        };
        let mut magic_boost = enchanted_damage - base_damage;
        let mut base = base_damage;
        if !player.is_using_item() || player.used_item_hand() != slot {
            magic_boost *= player.attack_strength_scale();
            base *= player.base_damage_scale();
        }
        let (yaw, position) = (player.rotation()[0], player.position());
        let weapon_knockback = player.weapon_knockback(weapon, 0.0);
        if knocks_back && self.deflect_by_attack(origin, target_id) {
            self.attack_sound(level, position, NO_DAMAGE_SOUND);
            return true;
        }
        let direction = swing_direction(yaw);
        let shoves = if knocks_back { Shoves { push: Some(STAB_KNOCKBACK), weapon: Some(weapon_knockback), direction } } else { Shoves { push: None, weapon: None, direction } };
        let total = if damages { base + magic_boost } else { 0.0 };
        let blow = match target {
            Member::Player(connection) if damages => self.player_suffers(connection, |player, arena| player.take_blow(&source, total, (&shoves, true), arena)),
            Member::Player(connection) => self.player_suffers(connection, |player, arena| player.take_shoves((&shoves, &source), arena)),
            Member::Entity(id) => self.stab_entity(level, id, (&source, total, damages), (&shoves, true), living),
        };
        let Some(blow) = blow else {
            return false;
        };
        let dismounted = dismounts && self.dismount_stabbed(level, target);
        let settings = self.shared.settings.play.clone();
        if let Some(player) = self.player_mut(origin) {
            for _ in 0..blow.pushes {
                player.slow_after_knockback(&settings);
            }
        }
        if !blow.hurt && !knocks_back && !dismounted {
            return false;
        }
        if magic_boost > 0.0 {
            self.to_trackers_and_self(origin, &play::animate(target_id, MAGIC_CRIT_ANIMATION));
        }
        if let Some(player) = self.player_mut(origin) {
            player.remember_hurt_mob(living.then_some(target_id));
        }
        let wears = self.hurts_living(level, target_id, living);
        self.item_attack_interaction(origin, (level, target, wears), (weapon, slot), (&source, blow.hurt));
        self.finish_hit(origin, living.then_some(blow.dealt));
        if living && blow.dealt > INDICATOR_THRESHOLD {
            let position = if dismounted { self.member_position(level, target).unwrap_or(blow.position) } else { blow.position };
            self.damage_indicator(level, [position[0], position[1] + f64::from(blow.height) * 0.5, position[2]], blow.dealt);
        }
        true
    }

    pub(super) fn stab_entity(&mut self, level: usize, target: i32, (source, damage, damages): (&DamageSource, f32, bool), (shoves, pushes_objects): (&Shoves, bool), living: bool) -> Option<Blow> {
        if let Some(part) = self.entities[level].dragon_part(target) {
            let mut blow = self.stab_part(level, &part, (source, damage, damages));
            blow.pushes = pushing(&self.with_struck(level, Member::Entity(target), (source, shoves.reads_loot()), |struck, random| shoves.resolve(struck, random)).unwrap_or_default());
            return Some(blow);
        }
        let mut entity = self.take_related(level, target)?;
        let controlled = self.controlled(level, &entity);
        let old_health = if living { health(&entity.data) } else { 0.0 };
        let mut effects = Vec::new();
        let hurt = damages && match entity.behavior {
            Behavior::Mob(_) => mob::hurt(&mut entity, source, damage, &Place { world: &self.shared.world, level, store: Some(&self.entities[level]) }, &mut effects),
            Behavior::Boat(_) | Behavior::Minecart(_) => vehicle::hurt(&mut entity, source, damage, &self.vehicle_hurt(), &mut effects),
            _ => entity.hurt_object(source, damage),
        };
        let shoves = shoves.resolve(&StruckVictim::of_entity(&entity, &self.shared.world.levels[level], source, shoves.reads_loot()), &mut entity.random);
        for shove in &shoves {
            extra_knockback(&mut entity, shove, (source, damage), pushes_objects, &mut effects);
            controlled.sync(&mut entity, &mut effects);
        }
        let blow = Blow {
            hurt,
            position: entity.body.position,
            height: entity.size().height,
            dealt: if living { old_health - health(&entity.data) } else { 0.0 },
            area: entity.bounding_box(),
            pushes: pushing(&shoves),
        };
        let removed = entity.removed && !matches!(entity.behavior, Behavior::Mob(_) | Behavior::Boat(_) | Behavior::Minecart(_));
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, target, blow.position, effects);
        if removed {
            self.discard_hurt(level, target, None, source);
        }
        Some(blow)
    }
}
