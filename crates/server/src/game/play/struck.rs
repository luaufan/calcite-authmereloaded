use crate::outbox::Outbox;
use calcite_data::attribute_ids::KNOCKBACK_RESISTANCE;
use calcite_data::effect_ids::BLINDNESS;
use calcite_protocol::play;


use super::PlayListener;
use super::advancements::Hurt;
use super::stats::Custom;
use super::body::Body;
use super::combat::{Arena, DamageSource};
use crate::game::combat_rules::knockback;
use crate::game::enchanted::WeaponKnockback;
use crate::game::enchanted_conditions::StruckVictim;
use calcite_random::LegacyRandom;
use crate::game::{Shared, send};
use crate::physics::Aabb;

pub struct Blow {
    pub hurt: bool,
    pub position: [f64; 3],
    pub height: f32,
    pub dealt: f32,
    pub area: Aabb,
    pub pushes: usize,
}

pub struct Shove {
    pub power: f32,
    pub direction: (f64, f64),
    pub from_effect: bool,
}

#[derive(Clone, Copy)]
pub struct Shoves<'a> {
    pub push: Option<f32>,
    pub weapon: Option<WeaponKnockback<'a>>,
    pub direction: (f64, f64),
}

impl Shoves<'_> {
    pub fn reads_loot(&self) -> bool {
        self.weapon.is_some_and(|weapon| weapon.reads_loot())
    }

    pub fn resolve(&self, struck: &StruckVictim, random: &mut LegacyRandom) -> Vec<Shove> {
        let push = self.push.map(|power| Shove { power, direction: self.direction, from_effect: false });
        let weapon = self.weapon.map(|weapon| Shove { power: weapon.power(struck, random), direction: self.direction, from_effect: true });
        push.into_iter().chain(weapon).collect()
    }
}

pub fn pushing(shoves: &[Shove]) -> usize {
    shoves.iter().filter(|shove| shove.power > 0.0).count()
}

impl PlayListener {
    pub fn body(&self) -> &Body {
        &self.movement.body
    }

    pub fn body_mut(&mut self) -> &mut Body {
        &mut self.movement.body
    }

    pub fn can_critical_attack(&mut self, shared: &Shared, commands: &Outbox) -> bool {
        let body = &self.movement.body;
        body.fall_distance > 0.0
            && !body.on_ground
            && !self.situated(shared, commands, |movement, situation| movement.body.on_climbable(&situation.place, &situation.physique))
            && !self.in_water()
            && !self.effects.has(BLINDNESS)
            && self.vehicle().is_none()
            && !self.entity_data.sprinting()
    }

    pub fn health(&self) -> f32 {
        self.entity_data.health()
    }

    pub fn has_effect(&self, effect: usize) -> bool {
        self.effects.has(effect)
    }

    pub fn take_blow(&mut self, source: &DamageSource, damage: f32, (shoves, unhurt): (&Shoves, bool), arena: &mut Arena) -> Blow {
        let old_health = self.health();
        let old_movement = self.movement.body.delta;
        let hurt = self.hurt(source, damage, arena);
        let pushes = if hurt || unhurt { self.take_knockback((shoves, source), old_movement, arena) } else { 0 };
        Blow {
            hurt,
            position: self.position(),
            height: self.dimensions(arena.shared).height,
            dealt: old_health - self.health(),
            area: self.bounding_box(arena.shared),
            pushes,
        }
    }

    pub fn take_shoves(&mut self, (shoves, source): (&Shoves, &DamageSource), arena: &mut Arena) -> Blow {
        let old_movement = self.movement.body.delta;
        let pushes = self.take_knockback((shoves, source), old_movement, arena);
        Blow {
            hurt: false,
            position: self.position(),
            height: self.dimensions(arena.shared).height,
            dealt: 0.0,
            area: self.bounding_box(arena.shared),
            pushes,
        }
    }

    fn take_knockback(&mut self, (shoves, source): (&Shoves, &DamageSource), old_movement: [f64; 3], arena: &Arena) -> usize {
        let struck = self.struck_victim((source, arena), shoves.reads_loot());
        let shoves = shoves.resolve(&struck, &mut self.random);
        for shove in &shoves {
            self.extra_knockback(shove, old_movement, arena.commands);
        }
        pushing(&shoves)
    }

    fn extra_knockback(&mut self, shove: &Shove, old_movement: [f64; 3], commands: &Outbox) {
        self.shove(shove.power, shove.direction);
        if std::mem::take(&mut self.combat.sync_velocity) {
            send(commands, play::set_entity_motion(self.entity_id, self.movement.body.delta));
            self.movement.body.delta = old_movement;
        }
    }

    pub fn struck(&mut self, hurt: &Hurt, blocked_stat: Option<i32>, arena: &mut Arena) {
        self.trigger(arena, |advancements, rewards| advancements.entity_hurt_player(hurt, rewards));
        if let Some(stat) = blocked_stat {
            self.award_stat(Custom::DamageBlockedByShield, stat, arena.commands, arena.scores);
        }
    }

    pub fn trigger_player_hurt_entity(&mut self, hurt: &Hurt, victim: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        self.trigger(arena, |advancements, rewards| advancements.player_hurt_entity(hurt, victim, rewards));
    }

    pub fn trigger_lightning_strike(&mut self, bolt: &calcite_loot::EntityFacts, bystanders: &[calcite_loot::EntityFacts], arena: &mut Arena) {
        let level = &arena.shared.world.levels[self.level];
        let origin = self.movement.body.position;
        self.trigger(arena, |advancements, rewards| advancements.lightning_strike((bolt, bystanders), (origin, level), rewards));
    }

    pub fn trigger_channeled(&mut self, victims: &[calcite_loot::EntityFacts], arena: &mut Arena) {
        self.trigger(arena, |advancements, rewards| advancements.channeled_lightning(victims, rewards));
    }

    pub fn shove_by(&mut self, power: f64, (x, z): (f64, f64)) {
        let resistance = self.attributes.value(KNOCKBACK_RESISTANCE);
        knockback(&mut self.movement.body, &mut self.random, resistance, power, x, z);
    }

    pub fn shove(&mut self, power: f32, (x, z): (f64, f64)) {
        let resistance = self.attributes.value(KNOCKBACK_RESISTANCE);
        knockback(&mut self.movement.body, &mut self.random, resistance, f64::from(power), x, z);
    }
}
