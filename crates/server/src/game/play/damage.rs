use calcite_data::attribute_ids::{ARMOR, ARMOR_TOUGHNESS, KNOCKBACK_RESISTANCE, MAX_HEALTH};
use crate::game::entities::ENTITY_DAMAGE;
use calcite_data::damage_tags::{
    BYPASSES_ARMOR, BYPASSES_COOLDOWN, BYPASSES_EFFECTS, BYPASSES_INVULNERABILITY,
    BYPASSES_RESISTANCE, DAMAGES_HELMET, IS_DROWNING, IS_FALL, IS_FIRE, IS_FREEZING, NO_HURT_SOUND,
    NO_IMPACT, NO_KNOCKBACK,
};
use calcite_data::damage_type_ids::{ENDER_PEARL, PLAYER_ATTACK, THORNS};
use calcite_data::effect_ids::{FIRE_RESISTANCE, INFESTED, RESISTANCE};
use calcite_data::game_rule_ids::{DROWNING_DAMAGE, FALL_DAMAGE, FIRE_DAMAGE, FREEZE_DAMAGE};
use calcite_items::EquipmentSlot;
use calcite_java::mth::{atan2, rad_to_deg};
use calcite_protocol::play::{self, DamageEvent};
use calcite_random::RandomSource;

use super::advancements::Broadcast;
use super::combat::{Arena, Culprit, DamageSource};
use super::combat_tracker::{CombatChange, Fall, FallLocation, Victim};
use super::sight::Signal;
use super::stats::Custom;
use super::PlayListener;
use crate::game::entities::mob::infested_launches;
use crate::game::combat_rules::{ARMOR_EFFECTIVENESS, damage_after_armor, knockback};
use crate::game::effect_rules::damage_after_resistance;
use crate::game::Shared;
use crate::world::game_events::Blow;
use crate::game::sounds::{PLAYERS, PlacedSound, SoundEvent, event_packet, sound_id, sound_packet};
use calcite_protocol::play::Sound;
use crate::outbox::Outbox;

const EASY: u8 = 1;
const HARD: u8 = 3;
const PEACEFUL: u8 = 0;
const COOLDOWN_THRESHOLD: i32 = 10;
const COOLDOWN_TICKS: i32 = 20;
const HURT_TICKS: i32 = 10;
const PLAYER_MEMORY_TICKS: i32 = 100;
const HELMET_FACTOR: f32 = 0.75;
const KNOCKBACK_POWER: f32 = 0.4;
const STAT_LIMIT: f32 = 3.402_823_5e37;
const STAT_SCALE: f32 = 10.0;
pub const DEATH_SOUND: &str = "minecraft:entity.player.death";
const THORNS_SOUND: &str = "minecraft:enchant.thorns.hit";
const PLAYER_TYPE: &str = "minecraft:player";

fn rules_protect(source: &DamageSource, arena: &Arena) -> bool {
    let rules = &arena.shared.world.rules;
    if source.is(IS_DROWNING) {
        return !rules.boolean(DROWNING_DAMAGE);
    }
    if source.is(IS_FALL) {
        return !rules.boolean(FALL_DAMAGE);
    }
    if source.is(IS_FIRE) {
        return !rules.boolean(FIRE_DAMAGE);
    }
    source.is(IS_FREEZING) && !rules.boolean(FREEZE_DAMAGE)
}

const LAST_BLOW_TICKS: i64 = 40;

pub fn catalyst_blow(last: Option<(Blow, i64)>, game_time: i64, killer: Option<u128>) -> Blow {
    match last {
        Some((blow, stamp)) if game_time - stamp <= LAST_BLOW_TICKS => blow,
        _ => Blow { kind: PLAYER_ATTACK.get() as u32, causing: killer, direct: killer },
    }
}

pub fn living_killer(source: &DamageSource) -> Option<&[(u32, i32)]> {
    source.causing.as_ref().filter(|killer| killer.living()).map(|killer| &killer.worn_enchantments[..])
}

pub fn catalyst_killer<'a>((last, remembered): (Option<(Blow, i64)>, Option<&'a [(u32, i32)]>), game_time: i64, lethal: Option<&'a DamageSource>) -> Option<&'a [(u32, i32)]> {
    let (blow, _) = last.filter(|&(_, stamp)| game_time - stamp <= LAST_BLOW_TICKS)?;
    let causing = blow.causing?;
    match lethal.filter(|source| source.causing.as_ref().is_some_and(|killer| killer.uuid == causing)) {
        Some(source) => living_killer(source),
        None => remembered,
    }
}

pub fn stat_amount(amount: f32) -> Option<i32> {
    (amount > 0.0).then_some(amount).and_then(capped_stat)
}

fn capped_stat(amount: f32) -> Option<i32> {
    (amount < STAT_LIMIT).then(|| (amount * STAT_SCALE).round() as i32)
}

impl PlayListener {
    pub fn culprit(&self, board: &crate::game::scoreboard::Scoreboard) -> Culprit {
        Culprit {
            aim: None,
            entity_id: self.entity_id,
            kind: calcite_data::entity_type_id(PLAYER_TYPE).expect("vanilla has players"),
            uuid: self.profile.id,
            score_name: self.profile.name.clone(),
            name: self.display_name(board),
            position: self.movement.body.position,
            creative: self.abilities.instabuild(),
            team: board.team_of(&self.profile.name).map(|team| team.name.clone()),
            held_name: Culprit::held_name(self.inventory.item_by_slot(EquipmentSlot::MainHand)),
            mob: false,
            living: true,
            player: true,
            may_build: self.abilities.may_build(),
            weapon: self.inventory.item_by_slot(EquipmentSlot::MainHand).filter(|stack| !stack.is_empty()).cloned(),
            worn_enchantments: crate::game::enchanted::worn_value_enchantments(|slot| self.inventory.item_by_slot(slot)),
            loot_facts: None,
            drop_random: None,
            pierces: false,
            disables_blocking: self.disables_blocking(),
            throws: None,
            projectile_fire: None,
            tamer: None,
        }
    }

    pub(super) fn dead_or_dying(&self) -> bool {
        self.entity_data.health() <= 0.0
    }

    pub(in crate::game) fn alive(&self) -> bool {
        !self.combat.removed && self.entity_data.health() > 0.0
    }

    pub fn is_invulnerable(&self) -> bool {
        self.carried.invulnerable() || self.timers.invulnerable_time > 0
    }

    pub(super) fn invulnerable_to(&self, source: &DamageSource, arena: &Arena) -> bool {
        self.combat.removed
            || self.is_invulnerable() && !source.is(BYPASSES_INVULNERABILITY) && !source.is_creative_player()
            || self.immune_by_enchantment(source, arena)
            || self.movement.changing_dimension && source.kind != ENDER_PEARL.get()
            || rules_protect(source, arena)
            || !self.movement.client_loaded()
    }

    fn may_be_harmed_by(&self, attacker: &Culprit, arena: &Arena) -> bool {
        !attacker.player || arena.shared.world.player_can_harm_player(self.profile.id, attacker.uuid)
    }

    pub(in crate::game) fn stir(&mut self) {
        self.pulse = self.pulse.wrapping_add(1);
        bump_player_pulse();
    }

    pub fn hurt(&mut self, source: &DamageSource, amount: f32, arena: &mut Arena) -> bool {
        self.stir();
        if self.invulnerable_to(source, arena) {
            return false;
        }
        if let Some(attacker) = &source.causing
            && !self.may_be_harmed_by(attacker, arena)
        {
            return false;
        }
        if self.abilities.invulnerable() && !source.is(BYPASSES_INVULNERABILITY) || self.dead_or_dying() {
            return false;
        }
        self.remove_entities_on_shoulder(arena.shared);
        let mut damage = amount;
        if source.scales_with_difficulty() {
            match arena.shared.difficulty() {
                PEACEFUL => damage = 0.0,
                EASY => damage = (damage / 2.0 + 1.0).min(damage),
                HARD => damage = damage * 3.0 / 2.0,
                _ => {}
            }
        }
        if damage == 0.0 && !source.knocks_back_at_zero_damage() || source.is(IS_FIRE) && self.effects.has(FIRE_RESISTANCE) {
            return false;
        }
        if self.is_sleeping() {
            self.rise_before_harm(arena.shared);
            self.signal(Signal::WakeUp { forceful: true, risen: true });
            self.defer_own_packets();
        }
        damage = damage.max(0.0);
        let original = damage;
        let blocked = self.apply_item_blocking(source, damage, arena);
        let blocked_amount = blocked.as_ref().map(|blocked| blocked.amount);
        damage -= blocked_amount.unwrap_or(0.0);
        let blocking = blocked.is_some();
        if source.is(DAMAGES_HELMET) && self.inventory.item_by_slot(EquipmentSlot::Head).is_some_and(|stack| !stack.is_empty()) {
            self.hurt_helmet(source, damage, arena);
            damage *= HELMET_FACTOR;
        }
        if !damage.is_finite() {
            damage = f32::MAX;
        }
        let full = !(self.combat.damage_cooldown > COOLDOWN_THRESHOLD && !source.is(BYPASSES_COOLDOWN));
        if full {
            self.combat.last_hurt = damage;
            self.combat.damage_cooldown = COOLDOWN_TICKS;
            self.actually_hurt(source, damage, arena);
            self.timers.hurt_time = HURT_TICKS;
        } else {
            if damage <= self.combat.last_hurt {
                return false;
            }
            self.actually_hurt(source, damage - self.combat.last_hurt, arena);
            self.combat.last_hurt = damage;
        }
        if let Some(attacker) = &source.causing {
            let age = self.timers.age;
            let kind = calcite_data::entity_type_id(PLAYER_TYPE).expect("vanilla has players");
            self.combat.remember(attacker, age, PLAYER_MEMORY_TICKS, source.angers(kind));
        }
        if full {
            match blocked.filter(|blocked| blocking && !blocked.broke) {
                Some(blocked) => self.on_blocked(blocked.sound),
                None => self.broadcast_damage_event(source, arena),
            }
            if !source.is(NO_IMPACT) && (!blocking || damage > 0.0) {
                self.combat.sync_velocity = true;
            }
            if !source.is(NO_KNOCKBACK) && !(blocking && damage <= 0.0) {
                self.deal_default_knockback(source, arena, blocking);
            }
        }
        if self.dead_or_dying() {
            if !self.check_totem_death_protection(source, arena) {
                if full {
                    self.play_voice(DEATH_SOUND, arena);
                    self.play_secondary_hurt_sound(source, arena);
                }
                self.die(source, arena);
            }
        } else if full {
            self.play_hurt_sound(source, arena);
            self.play_secondary_hurt_sound(source, arena);
        }
        if !blocking || damage > 0.0 {
            let game_time = arena.shared.world.levels[self.level].game_time();
            self.combat.last_damage = Some((source.kind, game_time));
            if !self.dead_or_dying() {
                self.combat.last_blow = Some((source.catalyst_blow(), game_time));
                self.combat.last_blow_worn = living_killer(source).map(<[_]>::to_vec);
            }
            self.infest(arena.shared);
        }
        let facts = source.hurt((original, damage, blocking));
        let blocked_stat = blocked_amount.and_then(capped_stat);
        match facts.blow.source.is_some() || facts.blow.direct.is_some() {
            true => self.signal(Signal::Struck(Box::new(facts.clone()), blocked_stat)),
            false => self.struck(&facts, blocked_stat, arena),
        }
        if let Some(player) = source.player_cause() {
            self.signal(Signal::HurtByPlayer(player, Box::new(facts)));
        }
        !blocking || damage > 0.0
    }

    fn infest(&mut self, shared: &Shared) {
        if !self.effects.has(INFESTED) {
            return;
        }
        let height = f64::from(self.dimensions(shared).height);
        let (position, rotation) = (self.position(), self.rotation());
        let launches = infested_launches(&mut self.random, position, height, rotation, shared.difficulty());
        if !launches.is_empty() {
            self.signal(Signal::Infested(launches));
        }
    }

    fn actually_hurt(&mut self, source: &DamageSource, amount: f32, arena: &mut Arena) {
        if self.invulnerable_to(source, arena) {
            return;
        }
        let mut damage = amount;
        if !source.is(BYPASSES_ARMOR) {
            self.hurt_armor(source, damage, arena);
            let armor = self.attributes.value(ARMOR).floor() as f32;
            let toughness = self.attributes.value(ARMOR_TOUGHNESS) as f32;
            let weapon = source.direct.as_ref().and_then(|direct| direct.weapon.as_ref());
            damage = damage_after_armor(damage, (armor, toughness), (weapon, |enchantments: &[(u32, i32)], fraction| self.struck_value((source, &*arena), (enchantments, ARMOR_EFFECTIVENESS), fraction)));
        }
        damage = self.after_magic_absorb(source, damage, arena);
        let original = damage;
        let absorption = self.entity_data.absorption();
        damage = (damage - absorption).max(0.0);
        self.set_absorption(absorption - (original - damage));
        if let Some(absorbed) = stat_amount(original - damage) {
            self.award_stat(Custom::DamageAbsorbed, absorbed, arena.commands, arena.scores);
        }
        if damage != 0.0 {
            self.food
                .cause_exhaustion(source.data().exhaustion, self.abilities.invulnerable());
            self.record_damage(source, damage, arena);
            self.set_health(self.entity_data.health() - damage);
            if damage < STAT_LIMIT {
                let taken = (damage * STAT_SCALE).round() as i32;
                self.award_stat(Custom::DamageTaken, taken, arena.commands, arena.scores);
            }
            self.vibrate(ENTITY_DAMAGE);
        }
    }

    fn after_magic_absorb(&mut self, source: &DamageSource, amount: f32, arena: &mut Arena) -> f32 {
        if source.is(BYPASSES_EFFECTS) {
            return amount;
        }
        let mut damage = amount;
        if let Some(amplifier) = self.effects.amplifier(RESISTANCE)
            && !source.is(BYPASSES_RESISTANCE)
        {
            let before = damage;
            damage = damage_after_resistance(damage, amplifier);
            if let Some(resisted) = stat_amount(before - damage) {
                self.award_stat(Custom::DamageResisted, resisted, arena.commands, arena.scores);
            }
        }
        self.after_protection(source, arena, damage)
    }

    fn record_damage(&mut self, source: &DamageSource, damage: f32, arena: &mut Arena) {
        let name = self.display_name(arena.scores.board);
        let victim = Victim {
            name: &name,
            alive: self.alive(),
            age: self.timers.age,
            kill_credit: None,
        };
        let body = &self.movement.body;
        let climbed = body.last_climbable().map(|pos| arena.shared.world.block_state(self.level, pos));
        let fall = Fall { distance: body.fall_distance as f32, location: FallLocation::current(climbed, self.in_water()) };
        let changes = self.combat.tracker.record_damage(source, damage, fall, &victim);
        self.apply_combat_changes(changes, arena);
    }

    pub(super) fn recheck_combat(&mut self, arena: &Arena) {
        let name = self.display_name(arena.scores.board);
        let victim = Victim {
            name: &name,
            alive: self.alive(),
            age: self.timers.age,
            kill_credit: None,
        };
        let changes = self.combat.tracker.recheck_status(&victim);
        self.apply_combat_changes(changes, arena);
    }

    pub(super) fn apply_combat_changes(&mut self, changes: Vec<CombatChange>, arena: &Arena) {
        for change in changes {
            let packet = match change {
                CombatChange::Entered => play::player_combat_enter(),
                CombatChange::Left(duration) => play::player_combat_end(duration),
            };
            self.send_in_order(arena.commands, packet);
        }
    }

    pub(super) fn set_health(&mut self, health: f32) {
        let max = self.attributes.value(MAX_HEALTH) as f32;
        self.entity_data.set_health(health.max(0.0).min(max));
    }

    pub(in crate::game) fn send_touched_health(&mut self, arena: &Arena) {
        self.vitals.send_health(arena.commands, &self.entity_data, &self.food);
    }

    pub(super) fn set_absorption(&mut self, absorption: f32) {
        let max = self.attributes.value(calcite_data::attribute_ids::MAX_ABSORPTION) as f32;
        self.entity_data.set_absorption(absorption.max(0.0).min(max));
    }

    fn broadcast_damage_event(&mut self, source: &DamageSource, arena: &Arena) {
        let packet = play::damage_event(&DamageEvent {
            entity_id: self.entity_id,
            damage_type: source.kind as i32,
            cause: source.causing.as_ref().map(|causing| causing.entity_id),
            direct: source.direct.as_ref().map(|direct| direct.entity_id),
            position: source.position,
        });
        self.send_in_order(arena.commands, packet.clone());
        self.signal(Signal::ToTrackers(packet));
    }

    fn deal_default_knockback(&mut self, source: &DamageSource, arena: &Arena, blocking: bool) {
        let (xd, zd) = source.knockback_direction(self.movement.body.position);
        let resistance = self.attributes.value(KNOCKBACK_RESISTANCE);
        knockback(&mut self.movement.body, &mut self.random, resistance, f64::from(KNOCKBACK_POWER), xd, zd);
        if blocking {
            return;
        }
        let yaw = self.movement.body.rotation[0];
        self.combat.hurt_dir = (rad_to_deg(atan2(zd, xd)) - f64::from(yaw)) as f32;
        self.send_in_order(arena.commands, play::hurt_animation(self.entity_id, self.combat.hurt_dir));
    }

    pub(super) fn play_voice(&mut self, sound: &'static str, arena: &Arena) {
        self.play_sound_to_others(sound, 1.0, 1.0, arena.shared);
    }

    pub(super) fn play_sound_to_others(&mut self, sound: &'static str, volume: f32, pitch: f32, shared: &Shared) {
        self.play_event_to_others(sound_id(sound).into(), volume, pitch, shared);
    }

    pub(super) fn play_event_to_others(&mut self, event: calcite_data::SoundEvent, volume: f32, pitch: f32, shared: &Shared) {
        let position = self.movement.body.position;
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let (packet, range) = event_packet(event, &Sound { source: PLAYERS, position, volume, pitch, seed });
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range,
            level: self.level,
            position,
            volume,
            packet,
        })));
    }

    fn play_hurt_sound(&mut self, source: &DamageSource, arena: &Arena) {
        if !source.is(NO_HURT_SOUND) {
            self.play_voice(source.data().hurt_sound, arena);
        }
    }

    fn play_secondary_hurt_sound(&mut self, source: &DamageSource, arena: &Arena) {
        if self.entity_data.silent() || source.kind != THORNS.get() {
            return;
        }
        self.play_sound_to_all(THORNS_SOUND, 1.0, 1.0, arena.commands, arena.shared);
    }

    pub(super) fn play_sound_to_all(&mut self, sound: &'static str, volume: f32, pitch: f32, commands: &Outbox, shared: &Shared) {
        let event = SoundEvent { name: sound, source: PLAYERS };
        let position = self.movement.body.position;
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let packet = sound_packet(&event, position, volume, pitch, seed);
        self.send_in_order(commands, packet.clone());
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range: None,
            level: self.level,
            position,
            volume,
            packet,
        })));
    }
}

thread_local! {
    static PLAYER_PULSE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(in crate::game) fn player_pulse() -> u64 {
    PLAYER_PULSE.with(std::cell::Cell::get)
}

fn bump_player_pulse() {
    PLAYER_PULSE.with(|pulse| pulse.set(pulse.get().wrapping_add(1)));
}
