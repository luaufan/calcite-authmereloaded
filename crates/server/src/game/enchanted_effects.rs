use calcite_data::{EntityEffect, FloatProvider, HolderSet, LevelValue, SoundHolder, damage_type_id};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_java::{mth, round_float};
use calcite_protocol::play::Sound;
use calcite_random::{LegacyRandom, RandomSource};

use super::{Game, send};
use super::entities::{Behavior, ENTITY_DIE, Effect, Member, game_event, mob};
use super::entities::arrow::ArrowKind;
use super::enchanted_conditions::tool_checks;
use crate::messages::ConnectionId;
use super::play::{Arena, Culprit, DamageSource, EffectInstance, IMPULSE_GRACE, Scores, Wear, disk_positions, look_transform};
use super::sounds::{PlacedSound, holder_packet};
use super::Listener;
use super::play::PlayListener;

const TICKS_PER_SECOND: f32 = 20.0;
const ENTITY_TYPES: &str = "minecraft:entity_type";
const MOB_EFFECTS: &str = "minecraft:mob_effect";

#[derive(Clone, Copy)]
pub struct Wielded {
    pub owner: Member,
    pub slot: EquipmentSlot,
}

#[derive(Clone, Copy)]
pub enum InUse {
    Worn(Wielded),
    Fired(Fired),
}

#[derive(Clone, Copy)]
pub struct Fired {
    pub projectile: i32,
    pub stack: FiredStack,
    pub on_break: FiredBreak,
}

#[derive(Clone, Copy)]
pub enum FiredStack {
    Weapon,
    Spawn,
}

#[derive(Clone, Copy)]
pub enum FiredBreak {
    Nothing,
    Own,
    Equipped(Member),
}

#[derive(Clone, Copy)]
pub struct Subject {
    pub member: Member,
    pub silent: bool,
    pub sound_source: i32,
    pub rotation: [f32; 2],
    pub in_water: bool,
}

pub struct Use<'a> {
    pub wielded: Option<InUse>,
    pub owner: Option<&'a Culprit>,
}

fn between(random: f32, min: &LevelValue, max: &LevelValue, level: i32) -> f32 {
    let min = min.calculate(level);
    random * (max.calculate(level) - min) + min
}

impl Game {
    pub(super) fn weapon_of(&self, level: usize, member: Member) -> Option<ItemStack> {
        match member {
            Member::Player(connection) => self.player(connection).map(PlayListener::weapon),
            Member::Entity(id) => self.entities[level].get(id).and_then(mob::state).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand)).cloned(),
        }
    }

    pub(super) fn culprit_of_member(&self, level: usize, member: Member) -> Option<Culprit> {
        match member {
            Member::Player(connection) => self.player(connection).map(|player| player.culprit(&self.scoreboard).aimed(player.aim(&self.shared))),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| self.entity_culprit(entity)),
        }
    }

    fn member_float(&mut self, level: usize, member: Member) -> f32 {
        match member {
            Member::Entity(id) => self.entities[level].get_mut(id).map_or(0.0, |entity| entity.random.next_float()),
            Member::Player(connection) => self.player_mut(connection).map_or(0.0, |player| player.random().next_float()),
        }
    }

    pub(super) fn member_random(&mut self, level: usize, member: Member) -> Option<&mut LegacyRandom> {
        match member {
            Member::Entity(id) => self.entities[level].get_mut(id).map(|entity| &mut entity.random),
            Member::Player(connection) => self.player_mut(connection).map(PlayListener::random),
        }
    }

    pub(super) fn member_sample(&mut self, level: usize, member: Member, provider: FloatProvider) -> f32 {
        self.member_random(level, member).map_or(0.0, |random| provider.sample(random))
    }

    fn member_int(&mut self, level: usize, member: Member, bound: i32) -> i32 {
        match member {
            Member::Entity(id) => self.entities[level].get_mut(id).map_or(0, |entity| entity.random.next_int_bounded(bound)),
            Member::Player(connection) => self.player_mut(connection).map_or(0, |player| player.random().next_int_bounded(bound)),
        }
    }

    pub(super) fn wear_wielded(&mut self, level: usize, wielded: Wielded, amount: i32) {
        match wielded.owner {
            Member::Player(connection) => self.wear_player_item(connection, wielded.slot, amount),
            Member::Entity(id) => self.wear_mob_item(level, id, wielded.slot, amount),
        }
    }

    fn wear_fired(&mut self, level: usize, fired: Fired, owner: Option<&Culprit>, amount: i32) {
        let shooter = owner
            .filter(|owner| owner.player)
            .and_then(|owner| self.in_game().find(|(_, player)| player.entity_id() == owner.entity_id))
            .map(|(id, _)| id);
        let Game { peers, entities, shared, spawning_item, scoreboard, .. } = self;
        let mut others = Vec::new();
        let place = &shared.world.levels[level];
        let stack = match fired.stack {
            FiredStack::Spawn => spawning_item.as_mut(),
            FiredStack::Weapon => match entities[level].get_mut(fired.projectile).map(|entity| &mut entity.behavior) {
                Some(Behavior::Arrow(arrow)) if arrow.kind == ArrowKind::Trident => Some(&mut arrow.item),
                Some(Behavior::Arrow(arrow)) => arrow.weapon.as_mut(),
                _ => None,
            },
        };
        let Some(stack) = stack.filter(|stack| !stack.is_empty()) else {
            return;
        };
        let tool = stack.clone();
        let player = shooter.and_then(|id| peers.get_mut(&id)).and_then(|peer| match &mut peer.listener {
            Listener::Play(player) => Some((player, &peer.commands)),
            _ => None,
        });
        let broken = match player {
            Some((player, commands)) => {
                let mut scores = Scores { board: scoreboard, to_others: &mut others };
                player.wear_stack(stack, amount, &mut Arena { commands, shared, scores: &mut scores }).is_some()
            }
            None => stack.hurt_and_break_unowned(amount, &mut tool_checks(place, &tool)),
        };
        if let Some(id) = shooter {
            self.broadcast_from(id, &others);
        }
        if !broken {
            return;
        }
        match fired.on_break {
            FiredBreak::Nothing => {}
            FiredBreak::Own => self.fired_item_broken(level, fired.projectile),
            FiredBreak::Equipped(holder) => self.equipped_item_broken(level, holder, &tool),
        }
    }

    fn fired_item_broken(&mut self, level: usize, projectile: i32) {
        let Some(entity) = self.entities[level].get_mut(projectile) else {
            return;
        };
        let Behavior::Arrow(arrow) = &mut entity.behavior else {
            return;
        };
        if arrow.kind != ArrowKind::Trident {
            arrow.weapon = None;
            return;
        }
        entity.removed = true;
        let position = entity.body.position;
        let effects = vec![Effect::Discard, game_event(entity, ENTITY_DIE)];
        self.apply_entity_effects(level, projectile, position, effects);
    }

    fn equipped_item_broken(&mut self, level: usize, holder: Member, broken: &ItemStack) {
        match holder {
            Member::Player(connection) => {
                let mut others = Vec::new();
                let Game { peers, scoreboard, .. } = self;
                if let Some(peer) = peers.get_mut(&connection)
                    && let Listener::Play(player) = &mut peer.listener
                {
                    let mut scores = Scores { board: scoreboard, to_others: &mut others };
                    player.equipment_broken(broken, EquipmentSlot::MainHand, &peer.commands, &mut scores);
                }
                self.broadcast_from(connection, &others);
            }
            Member::Entity(id) => {
                let Some(entity) = self.entities[level].get_mut(id).filter(|entity| matches!(entity.behavior, Behavior::Mob(_))) else {
                    return;
                };
                let mut effects = Vec::new();
                mob::equipment_broken(entity, EquipmentSlot::MainHand, broken, &mut effects);
                let position = entity.body.position;
                self.apply_entity_effects(level, id, position, effects);
            }
        }
    }

    fn wear_mob_item(&mut self, level: usize, id: i32, slot: EquipmentSlot, amount: i32) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let mut effects = Vec::new();
        if matches!(entity.behavior, Behavior::Mob(_)) {
            let place = &self.shared.world.levels[level];
            place.random.draw_shared(|random| mob::hurt_and_break(&mut entity, (slot, amount), (place, random), &mut effects));
        }
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
    }

    fn wear_player_item(&mut self, connection: ConnectionId, slot: EquipmentSlot, amount: i32) {
        let mut others = Vec::new();
        let Game { peers, scoreboard, shared, .. } = self;
        if let Some(peer) = peers.get_mut(&connection)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: scoreboard, to_others: &mut others };
            player.hurt_equipped(slot, amount, &mut Wear { shared, commands: &peer.commands, scores: &mut scores });
        }
        self.broadcast_from(connection, &others);
    }

    pub(super) fn impulse_member(&mut self, level: usize, member: Member, push: [f64; 3]) {
        match member {
            Member::Player(connection) => {
                let packet = self.player_mut(connection).map(|player| player.impulse(push));
                if let (Some(packet), Some(peer)) = (packet, self.peers.get(&connection)) {
                    send(&peer.commands, packet);
                }
            }
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] + push[axis]);
                    entity.sync_velocity = true;
                    if let Some(mob) = mob::state_mut(entity) {
                        mob.living.impulse_grace_time = mob.living.impulse_grace_time.max(IMPULSE_GRACE);
                    }
                }
            }
        }
    }

    fn apply_mob_effect(&mut self, level: usize, target: Member, effects: &HolderSet, [duration, amplifier]: [(&LevelValue, &LevelValue); 2], enchantment_level: i32) {
        let choices = effects.members(MOB_EFFECTS);
        let living = match target {
            Member::Player(_) => true,
            Member::Entity(id) => self.entities[level].get(id).and_then(mob::state).is_some(),
        };
        if !living || choices.is_empty() {
            return;
        }
        let picked = choices[self.member_int(level, target, choices.len() as i32) as usize];
        let duration = between(self.member_float(level, target), duration.0, duration.1, enchantment_level) * TICKS_PER_SECOND;
        let amplifier = round_float(between(self.member_float(level, target), amplifier.0, amplifier.1, enchantment_level));
        self.add_member_effect(level, target, EffectInstance::new(picked as usize, round_float(duration), amplifier.max(0), false, true), None);
    }

    fn play_enchanted_sound(&mut self, level: usize, target: &Subject, (sounds, volume, pitch): (&[SoundHolder], FloatProvider, FloatProvider), (enchantment_level, at): (i32, [f64; 3])) {
        if target.silent || sounds.is_empty() {
            return;
        }
        let index = (enchantment_level - 1).clamp(0, sounds.len() as i32 - 1) as usize;
        let volume = self.member_sample(level, target.member, volume);
        let pitch = self.member_sample(level, target.member, pitch);
        let seed = self.shared.world.levels[level].sound_seeds.borrow_mut().next_long();
        let (packet, range) = holder_packet(sounds[index], &Sound { source: target.sound_source, position: at, volume, pitch, seed });
        self.send_sound(&PlacedSound { range, level, position: at, volume, packet }, None);
    }

    pub(super) fn run_entity_effect(&mut self, level: usize, (effect, enchantment_level): (&'static EntityEffect, i32), item: &Use, (target, at): (&Subject, [f64; 3])) {
        match effect {
            EntityEffect::Summon { kinds, join_team } => {
                let team = join_team.then(|| self.culprit_of_member(level, target.member).and_then(|culprit| culprit.team)).flatten();
                let cause = item.owner.filter(|owner| owner.player).map(|owner| owner.uuid);
                self.summon_at(level, &kinds.members(ENTITY_TYPES), at, (cause, team));
            }
            EntityEffect::Sound { sounds, volume, pitch } => self.play_enchanted_sound(level, target, (sounds, *volume, *pitch), (enchantment_level, at)),
            EntityEffect::Explode(blasting) => self.explode_enchanted(level, (blasting, enchantment_level), target, at),
            EntityEffect::ReplaceDisk { radius, height, replacement } => {
                if self.mob_may_not_grief(level, target.member) {
                    return;
                }
                let positions = disk_positions((radius, height), replacement.offset, enchantment_level, at);
                self.replace_blocks(level, target.member, replacement, &positions);
            }
            EntityEffect::ReplaceBlock(replacement) => {
                let pos = std::array::from_fn(|axis| mth::floor(at[axis]) + replacement.offset[axis]);
                self.replace_blocks(level, target.member, replacement, &[pos]);
            }
            EntityEffect::Impulse { direction, scale, magnitude } => {
                let turned = look_transform(target.rotation, *direction);
                let magnitude = f64::from(magnitude.calculate(enchantment_level));
                let push: [f64; 3] = std::array::from_fn(|axis| turned[axis] * scale[axis] * magnitude);
                self.impulse_member(level, target.member, push);
            }
            EntityEffect::Particles(spawn) => self.spawn_member_particles(level, target.member, spawn, at),
            EntityEffect::Disk(disk) => self.place_member_disk(level, target.member, (disk, enchantment_level), at),
            EntityEffect::Ignite(seconds) => self.ignite_member(level, target.member, mth::floor(f64::from(seconds.calculate(enchantment_level) * TICKS_PER_SECOND))),
            EntityEffect::MobEffect { effects, min_duration, max_duration, min_amplifier, max_amplifier } => {
                self.apply_mob_effect(level, target.member, effects, [(min_duration, max_duration), (min_amplifier, max_amplifier)], enchantment_level);
            }
            EntityEffect::Damage { damage_type, min, max } => {
                let amount = between(self.member_float(level, target.member), min, max, enchantment_level);
                let Some(kind) = damage_type_id(damage_type) else {
                    return;
                };
                let mut source = DamageSource::of(kind);
                source.causing = item.owner.cloned();
                source.direct = item.owner.cloned();
                self.hurt_member(level, target.member, &source, amount);
            }
            EntityEffect::ItemDamage(amount) => {
                let amount = amount.calculate(enchantment_level) as i32;
                match item.wielded {
                    Some(InUse::Worn(wielded)) => self.wear_wielded(level, wielded, amount),
                    Some(InUse::Fired(fired)) => self.wear_fired(level, fired, item.owner, amount),
                    None => {}
                }
            }
            EntityEffect::Exhaustion(amount) => {
                if let Member::Player(connection) = target.member
                    && let Some(player) = self.player_mut(connection)
                {
                    player.exhaust(amount.calculate(enchantment_level));
                }
            }
            EntityEffect::RunFunction(function) => self.run_enchanted_function(level, function, target, at),
            EntityEffect::SetBlockProperties { properties, offset, game_event } => self.set_block_properties(level, (properties, *offset, *game_event), target.member, at),
        }
    }

    pub(super) fn run_located_effect(&mut self, level: usize, member: Member, (effect, enchantment_level): (&'static EntityEffect, i32), slot: EquipmentSlot) {
        let entity_id = match member {
            Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
            Member::Entity(id) => Some(id),
        };
        let Some(facts) = entity_id.and_then(|id| self.facts(level, id)) else {
            return;
        };
        let owner = self.culprit_of_member(level, member);
        let item = Use { wielded: Some(InUse::Worn(Wielded { owner: member, slot })), owner: owner.as_ref() };
        self.run_entity_effect(level, (effect, enchantment_level), &item, (&facts.subject(), facts.position));
    }
}
