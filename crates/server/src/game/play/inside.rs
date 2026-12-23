use crate::outbox::Outbox;
use std::sync::LazyLock;

use calcite_data::damage_type_ids::FREEZE;
use calcite_data::effect_ids::FREEZING;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{FluidType, entity_type_id, entry_id, tags};
use calcite_items::EquipmentSlot;
use calcite_physics::CollisionContext;
use calcite_random::RandomSource;


use super::advancements::Broadcast;
use super::body::{Body, Collider, Place};
use super::combat::{Arena, DamageSource};
use crate::game::play::equipment::ARMOR_SLOTS;
use super::EffectInstance;
use crate::world::game_events::Source;
use super::{PlayListener, SPECTATOR, Scores};
use crate::game::Shared;
use crate::game::freezing::{Chill, damage, frozen_for, thawed, update_slowdown};
use crate::game::inside::{Insider, Outcome, Surroundings, apply_block_effects, extinguish_fire, in_rain, survey};
use crate::game::sounds::PLAYERS;
use crate::physics::{Dimensions, Movement};
use crate::world::World;
use crate::world::interaction::within_border;

const PLAYER_TYPE: &str = "minecraft:player";
const ITEMS: &str = "minecraft:item";
const FREEZE_IMMUNE_WEARABLES: &str = "minecraft:freeze_immune_wearables";
const LEATHER_BOOTS: &str = "minecraft:leather_boots";
const FIRE_IMMUNE_TICKS: i32 = 20;

pub(super) static PLAYER: LazyLock<usize> = LazyLock::new(|| entity_type_id(PLAYER_TYPE).expect("vanilla has players"));

struct PlayerInsider<'p, 'a, 'b> {
    player: &'p mut PlayListener,
    arena: &'p mut Arena<'a, 'b>,
    old_position: [f64; 3],
    entered: Vec<(bool, calcite_data::BlockState)>,
}

impl PlayListener {
    pub(super) fn apply_block_effects(
        &mut self,
        (commands, shared, scores): (&Outbox, &mut Shared, &mut Scores),
        announcements: &mut Vec<Broadcast>,
        old_position: [f64; 3],
    ) {
        let movements = self.movement.body.take_final_movements(old_position);
        if self.game_mode == SPECTATOR || self.combat.removed {
            return;
        }
        self.apply_effects_along((commands, shared, scores), announcements, old_position, &movements);
        self.movement.body.keep_final_movements(movements);
    }

    pub(in crate::game) fn move_by_shulker(&mut self, commands: &Outbox, shared: &Shared, vector: [f64; 3]) {
        self.situated(shared, commands, |movement, situation| movement.body.move_by_shulker(&situation.place, &situation.physique, vector));
    }

    pub(in crate::game) fn move_by_piston(
        &mut self,
        (commands, shared, scores): (&Outbox, &mut Shared, &mut Scores),
        announcements: &mut Vec<Broadcast>,
        vector: [f64; 3],
    ) {
        let from = self.movement.body.position;
        let game_time = shared.world.levels[self.level].game_time();
        self.situated(shared, commands, |movement, situation| movement.body.move_by_piston(&situation.place, &situation.physique, vector, game_time));
        let to = self.movement.body.position;
        if self.game_mode != SPECTATOR && !self.combat.removed {
            self.apply_effects_along((commands, shared, scores), announcements, from, &[Movement { from, to, original: None }]);
        }
        self.movement.body.remove_latest_movement();
    }

    fn apply_effects_along(
        &mut self,
        (commands, shared, scores): (&Outbox, &mut Shared, &mut Scores),
        announcements: &mut Vec<Broadcast>,
        old_position: [f64; 3],
        movements: &[Movement],
    ) {
        let size = self.dimensions(shared);
        let context = self.collision_context();
        let (level, peaceful) = (self.level, shared.difficulty() == 0);
        let body = &self.movement.body;
        let survey = shared.world.reading_loaded(level, |world| {
            let around = surroundings(world, level, size, &context, peaceful);
            let survey = survey(body, &around, movements, None, true);
            in_rain(body, &around);
            survey
        });
        let shared = &*shared;
        let around = surroundings(&shared.world, level, size, &context, peaceful);
        let mut arena = Arena { commands, shared, scores };
        let mut insider = PlayerInsider { player: self, arena: &mut arena, old_position, entered: Vec::new() };
        apply_block_effects(&mut insider, &around, survey);
        let entered = insider.entered;
        for (slid, state) in entered {
            if !slid && !self.advancements.watches_entering(state) {
                continue;
            }
            let (advancements, mut rewards) = self.rewards(arena.commands, shared, arena.scores.board, announcements);
            if slid {
                advancements.slide_down_block(state, &mut rewards);
            } else {
                advancements.enter_block(state, &mut rewards);
            }
        }
    }

    pub(super) fn tick_freezing(&mut self, arena: &mut Arena) {
        let chill = Chill { in_powder_snow: self.timers.in_powder_snow, freezing_effect: self.effects.has(FREEZING) };
        let before = self.entity_data.ticks_frozen();
        let frozen = thawed(before, &chill, || self.can_freeze());
        if frozen != before {
            self.entity_data.set_ticks_frozen(frozen);
        }
        update_slowdown(&mut self.attributes, frozen);
        if let Some(amount) = damage(i64::from(self.timers.age), frozen, &chill, || self.can_freeze()) {
            self.hurt(&DamageSource::of(FREEZE.get()), amount, arena);
        }
    }

    pub(super) fn freeze_for_ticks(&mut self, ticks: i32) {
        if self.can_freeze() {
            self.entity_data.set_ticks_frozen(frozen_for(self.entity_data.ticks_frozen(), ticks));
        }
    }

    fn can_freeze(&self) -> bool {
        if self.game_mode == SPECTATOR {
            return false;
        }
        let tags = tags();
        let wearables = tags.get(ITEMS, FREEZE_IMMUNE_WEARABLES);
        let immune = ARMOR_SLOTS.iter().any(|slot| {
            self.inventory.item_by_slot(*slot).is_some_and(|stack| wearables.is_some_and(|items| items.contains(&stack.item)))
        });
        !immune && !calcite_data::freeze_immune(*PLAYER) && self.timers.fire <= 0
    }

    pub(in crate::game) fn collision_context(&self) -> CollisionContext {
        self.collider().context(self.movement.body.fall_distance, self.movement.body.position[1])
    }

    pub(in crate::game) fn collider(&self) -> Collider {
        Collider {
            living: true,
            player: true,
            descending: self.entity_data.shift_key_down(),
            walks_on_powder_snow: self.inventory.item_by_slot(EquipmentSlot::Feet).is_some_and(|stack| Some(stack.item) == entry_id(ITEMS, LEATHER_BOOTS)),
            held_item: self.inventory.item_by_slot(EquipmentSlot::MainHand).map(|stack| stack.item),
            ..Collider::default()
        }
    }
}

impl PlayListener {
    pub fn extinguish_fire(&mut self, arena: &mut Arena) {
        let old_position = self.position();
        let mut insider = PlayerInsider { player: self, arena, old_position, entered: Vec::new() };
        extinguish_fire(&mut insider);
    }
}

impl Insider for PlayerInsider<'_, '_, '_> {
    fn kind(&self) -> usize {
        *PLAYER
    }

    fn visited_fluid(&mut self, kind: FluidType) {
        self.player.movement.wetness.contact.visited_during_movement(kind);
    }

    fn living(&self) -> bool {
        true
    }

    fn player(&self) -> bool {
        true
    }

    fn alive(&self) -> bool {
        self.player.alive()
    }

    fn body(&self) -> &Body {
        &self.player.movement.body
    }

    fn body_mut(&mut self) -> &mut Body {
        &mut self.player.movement.body
    }

    fn width(&self) -> f32 {
        self.player.dimensions(self.arena.shared).width
    }

    fn old_position(&self) -> [f64; 3] {
        self.old_position
    }

    fn known_movement(&self) -> [f64; 3] {
        self.player.movement.known_movement()
    }

    fn fire_ticks(&self) -> i32 {
        self.player.timers.fire
    }

    fn set_fire_ticks(&mut self, ticks: i32) {
        self.player.set_remaining_fire_ticks(ticks);
    }

    fn burning_time(&self) -> f64 {
        self.player.attributes.value(calcite_data::attribute_ids::BURNING_TIME)
    }

    fn fire_immune(&self) -> bool {
        false
    }

    fn on_fire(&self) -> bool {
        self.player.timers.fire > 0
    }

    fn fire_immune_ticks(&self) -> i32 {
        FIRE_IMMUNE_TICKS
    }

    fn ticks_frozen(&self) -> i32 {
        self.player.entity_data.ticks_frozen()
    }

    fn set_ticks_frozen(&mut self, ticks: i32) {
        self.player.entity_data.set_ticks_frozen(ticks);
    }

    fn can_freeze(&self) -> bool {
        self.player.can_freeze()
    }

    fn set_in_powder_snow(&mut self) {
        self.player.timers.in_powder_snow = true;
    }

    fn hurt(&mut self, source: &DamageSource, amount: f32) -> bool {
        self.player.hurt(source, amount, self.arena)
    }

    fn invulnerable_to(&self, source: &DamageSource) -> bool {
        self.player.invulnerable_to(source, self.arena)
    }

    fn add_effect(&mut self, effect: EffectInstance) {
        self.player.add_effect(effect, self.arena);
    }

    fn silent(&self) -> bool {
        self.player.entity_data.silent()
    }

    fn extinguish_cooldown(&self) -> i32 {
        self.player.timers.extinguish_cooldown
    }

    fn set_extinguish_cooldown(&mut self, ticks: i32) {
        self.player.timers.extinguish_cooldown = ticks;
    }

    fn plays_sounds_silently(&self) -> bool {
        false
    }

    fn sound_source(&self) -> i32 {
        PLAYERS
    }

    fn next_float(&mut self) -> f32 {
        self.player.random.next_float()
    }

    fn stepping_carefully(&self) -> bool {
        self.player.entity_data.shift_key_down()
    }

    fn lava_hurt_sound(&self) -> bool {
        true
    }

    fn client_authoritative(&self) -> bool {
        true
    }

    fn ignores_bubble_columns(&self) -> bool {
        self.player.abilities.flying()
    }

    fn weaving(&self) -> bool {
        self.player.effects.has(calcite_data::effect_ids::WEAVING)
    }

    fn make_stuck(&mut self, multiplier: [f64; 3]) {
        if !self.player.abilities.flying() {
            let body = self.body_mut();
            body.reset_fall();
            body.stuck = multiplier;
        }
        self.player.try_reset_impulse();
    }

    fn fire_ignite_bonus(&mut self) -> i32 {
        self.arena.shared.world.levels[self.player.level].random.draw_shared(|random| random.next_int_in_range(1, 3))
    }

    fn may_interact(&self, pos: [i32; 3]) -> bool {
        let shared = self.arena.shared;
        !self.player.under_spawn_protection(shared, pos) && within_border(&shared.world.levels[self.player.level].border, pos)
    }

    fn vibration_source(&self) -> Source {
        self.player.vibration_source()
    }

    fn spawn_protected(&self, pos: [i32; 3]) -> bool {
        self.player.under_spawn_protection(self.arena.shared, pos)
    }

    fn outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::EnteredBlock(state) => self.entered.push((false, state)),
            Outcome::SlidDown(state) => self.entered.push((true, state)),
            Outcome::Portal(pos, state, cursor) => self.player.portal_inside((pos, cursor), state, self.arena.shared),
            other => self.player.inside_outcomes.push(other),
        }
    }
}

fn surroundings<'w>(world: &'w World, level: usize, size: Dimensions, context: &'w CollisionContext, peaceful: bool) -> Surroundings<'w> {
    Surroundings {
        world,
        level,
        place: Place { world, level, size },
        context,
        mob_griefing: world.rules.boolean(MOB_GRIEFING),
        peaceful,
    }
}
