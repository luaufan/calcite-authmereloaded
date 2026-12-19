use calcite_data::damage_type_ids::{IN_WALL, ON_FIRE, OUT_OF_WORLD, OUTSIDE_BORDER, STARVE};
use calcite_nbt::Compound;

use super::combat::{Arena, DamageSource};
use super::enchanted_location::Grounds;
use super::PlayListener;
use crate::game::Shared;
use crate::game::entities::Entities;
use crate::physics::in_wall;
use crate::world::interaction::box_within_bounds;

const FIRE_INTERVAL: i32 = 20;
const FIRE_DAMAGE: f32 = 1.0;
const VOID_DEPTH: i32 = 64;
const VOID_DAMAGE: f32 = 4.0;
const LIGHTNING_BURN_TICKS: i32 = 160;
const STARVE_DAMAGE: f32 = 1.0;
const IN_WALL_DAMAGE: f32 = 1.0;
const HURT_BY_MOB_TIMEOUT: u32 = 100;
const ACTIVE_EFFECTS: &str = "active_effects";

impl PlayListener {
    pub(super) fn tick_damage_cooldown(&mut self) {
        if self.combat.damage_cooldown > 0 {
            self.combat.damage_cooldown -= 1;
        }
    }

    pub fn struck_by_lightning(&mut self) {
        self.set_remaining_fire_ticks(self.timers.fire + 1);
        if self.timers.fire == 0 {
            self.ignite_for_ticks(LIGHTNING_BURN_TICKS);
        }
    }

    pub fn remaining_fire_ticks(&self) -> i32 {
        self.timers.fire
    }

    pub fn set_remaining_fire_ticks(&mut self, ticks: i32) {
        self.timers.fire = if self.abilities.invulnerable() { ticks.min(1) } else { ticks };
    }

    pub fn ignite_for_ticks(&mut self, ticks: i32) {
        let burning_time = self.attributes.value(calcite_data::attribute_ids::BURNING_TIME);
        let ticks = calcite_java::mth::ceil_double(f64::from(ticks) * burning_time);
        if self.timers.fire < ticks {
            self.set_remaining_fire_ticks(ticks);
        }
        self.entity_data.set_ticks_frozen(0);
    }

    pub(super) fn burn(&mut self, arena: &mut Arena) {
        if self.timers.fire > 0 && self.timers.fire % FIRE_INTERVAL == 0 && !self.in_lava() {
            self.hurt(&DamageSource::of(ON_FIRE.get()), FIRE_DAMAGE, arena);
        }
    }

    pub(super) fn check_below_world(&mut self, arena: &mut Arena) {
        let min_y = arena.shared.world.levels[self.level].min_y();
        if self.movement.body.position[1] < f64::from(min_y - VOID_DEPTH) {
            self.hurt(&DamageSource::of(OUT_OF_WORLD.get()), VOID_DAMAGE, arena);
        }
    }

    pub(super) fn tick_placed(&mut self, grounds: &mut Grounds, entities: &mut Entities) {
        if self.is_alive() && !self.is_removed() {
            let walled = !self.is_spectator() && self.in_wall(grounds.shared);
            let mut arena = Arena { commands: grounds.commands, shared: grounds.shared, scores: grounds.scores };
            if walled {
                self.hurt(&DamageSource::of(IN_WALL.get()), IN_WALL_DAMAGE, &mut arena);
            } else {
                self.hurt_outside_border(&mut arena);
            }
            self.breathe(&mut arena, entities);
            self.track_block_position(grounds);
        }
    }

    pub(super) fn tick_living(&mut self, arena: &mut Arena, entities: &mut Entities) {
        self.tick_death(arena, entities);
        self.combat.tick_memories(self.timers.age, HURT_BY_MOB_TIMEOUT);
        self.tick_effects(arena);
    }

    fn hurt_outside_border(&mut self, arena: &mut Arena) {
        let border = &arena.shared.world.levels[self.level].border;
        if box_within_bounds(border, &self.bounding_box(arena.shared)) {
            return;
        }
        let [x, _, z] = self.position();
        let distance = border.distance_to_edge(x, z) + border.safe_zone();
        let per_block = border.damage_per_block();
        if distance < 0.0 && per_block > 0.0 {
            let damage = ((-distance * per_block).floor() as i32).max(1);
            self.hurt(&DamageSource::of(OUTSIDE_BORDER.get()), damage as f32, arena);
        }
    }

    fn in_wall(&self, shared: &mut Shared) -> bool {
        let [x, y, z] = self.position();
        let eye = [x, y + self.eye_height(shared), z];
        let (level, width) = (self.level, self.dimensions(shared).width);
        shared.world.reading_loaded(level, |world| in_wall(world, level, eye, width))
    }

    pub fn stick_arrow(&mut self) {
        self.entity_data.stick_arrow();
    }

    pub fn stick_stinger(&mut self) {
        self.entity_data.stick_stinger();
    }

    pub(super) fn starve(&mut self, arena: &mut Arena) {
        self.hurt(&DamageSource::of(STARVE.get()), STARVE_DAMAGE, arena);
    }

    pub(super) fn combat_nbt(&self) -> Compound {
        let mut out = Compound::new();
        if let Some(effects) = self.effects.save() {
            out.insert(ACTIVE_EFFECTS.to_owned(), effects);
        }
        self.combat.save(self.timers.age, &mut out);
        out
    }

    pub(super) fn take_saved_effects(kept: &mut Compound) -> super::effects::Effects {
        super::effects::Effects::load(kept.remove(ACTIVE_EFFECTS).as_ref())
    }
}
