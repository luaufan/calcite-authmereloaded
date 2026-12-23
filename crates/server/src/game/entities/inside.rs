use super::vibration_source;
use calcite_data::effect_ids::{POISON, WEAVING};
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{FluidType, ShapeRule, tags};
use calcite_items::EquipmentSlot;
use calcite_data::Block;
use calcite_physics::{CollisionContext, VoxelShape, block_collision_shape};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::data::{SILENT, TICKS_FROZEN};
use super::entity::{Behavior, Entity};
use super::Entities;
use super::mob;
use super::tick::Effect;
use crate::game::inside::{Insider, Outcome, Surroundings, apply_block_effects, inside_block, survey};
use crate::game::play::equipment::ARMOR_SLOTS;
use crate::game::play::DamageSource;
use crate::world::game_events::Source;
use crate::game::play::body::{Body, Collider, Place};
use crate::game::play::EffectInstance;
use crate::physics::{Intersection, Movement};
use crate::world::portal_kind::{PortalKind, portal_kind};
use crate::world::{Level, World};

const ITEM_TAGS: &str = "minecraft:item";
const ITEM_REGISTRY: &str = "minecraft:item";
const FREEZE_IMMUNE_WEARABLES: &str = "minecraft:freeze_immune_wearables";
const LEATHER_BOOTS: &str = "minecraft:leather_boots";
const POWDER_SNOW: &str = "minecraft:powder_snow";
const LAVA_SOUND_PERIOD: i32 = 10;
const PROJECTILE_DRAG: f64 = -0.03;
const PROJECTILE_PUSH_ABOVE: f64 = 0.1;
const PROJECTILE_PUSH_INSIDE: f64 = 0.06;
const BEE_POISON_TICKS: i32 = 25;

#[test]
fn leather_horse_armor_prevents_freezing() {
    let mut horse = mob::create_mob(calcite_data::entity_type_id("minecraft:horse").unwrap(), 1).unwrap();
    assert!(!horse.wearing_freeze_immune_wearables());
    let armor = mob::stack_of("minecraft:leather_horse_armor");
    mob::mob_mut(&mut horse.behavior).equipment.set(EquipmentSlot::Body, Some(armor));
    assert!(horse.wearing_freeze_immune_wearables());
}

pub struct EntityInsider<'a> {
    pub entity: &'a mut Entity,
    pub old_position: [f64; 3],
    pub place: crate::game::entities::mob::Place<'a>,
    pub effects: &'a mut Vec<Effect>,
}

impl Entity {
    fn affected_by_blocks(&self) -> bool {
        !self.removed && (!self.no_physics || crate::game::entities::mob::is_vex(self))
    }

    pub fn apply_block_effects(&mut self, world: &World, level: usize, old_position: [f64; 3], effects: &mut Vec<Effect>) {
        self.apply_block_effects_among(world, level, None, old_position, effects);
    }

    pub fn apply_block_effects_among(&mut self, world: &World, level: usize, store: Option<&Entities>, old_position: [f64; 3], effects: &mut Vec<Effect>) {
        if !self.affected_by_blocks() {
            return;
        }
        let movements = self.body.take_final_movements(old_position);
        self.apply_block_effects_for((world, level, store), old_position, (&movements, true), effects);
        self.body.keep_final_movements(movements);
    }

    pub fn apply_block_effects_for_last_movements(&mut self, world: &World, level: usize, old_position: [f64; 3], effects: &mut Vec<Effect>) {
        if !self.affected_by_blocks() {
            return;
        }
        let movements = self.body.last_final_movements();
        self.apply_block_effects_for((world, level, None), old_position, (&movements, true), effects);
        self.body.keep_final_movements(movements);
    }

    pub fn apply_block_effects_along(&mut self, (world, level): (&World, usize), old_position: [f64; 3], movement: Movement, effects: &mut Vec<Effect>) {
        if self.affected_by_blocks() {
            self.apply_block_effects_for((world, level, None), old_position, (&[movement], true), effects);
        }
    }

    pub fn apply_block_effects_without_fall(&mut self, world: &World, level: usize, old_position: [f64; 3], effects: &mut Vec<Effect>) {
        if self.affected_by_blocks() {
            let movement = Movement { from: old_position, to: self.body.position, original: None };
            self.apply_block_effects_for((world, level, None), old_position, (&[movement], false), effects);
        }
    }

    pub fn apply_point_block_effects(&mut self, world: &World, level: usize, effects: &mut Vec<Effect>) {
        if self.affected_by_blocks() {
            let at = self.body.position;
            self.apply_block_effects_for((world, level, None), at, (&[Movement { from: at, to: at, original: None }], true), effects);
        }
        self.body.clear_movements();
    }

    pub fn inside_block(&mut self, (world, level): (&World, usize), pos: [i32; 3], effects: &mut Vec<Effect>) {
        let size = self.size();
        let context = self.collision_context();
        let around = Surroundings {
            world,
            level,
            place: Place { world, level, size },
            context: &context,
            mob_griefing: world.rules.boolean(MOB_GRIEFING),
            peaceful: false,
        };
        let old_position = self.body.position;
        let mut insider = EntityInsider { entity: self, old_position, place: mob::Place { world, level, store: None }, effects };
        let state = world.block_state(level, pos);
        let at = Intersection { pos, state, step: 0, block: true, fluid: false, precise: true, centered: false, cursor: pos };
        inside_block(&mut insider, &around, &at);
    }

    pub fn inside_bubble_columns(&mut self, (world, level): (&World, usize), effects: &mut Vec<Effect>) {
        let area = self.bounding_box();
        let [min_x, min_y, min_z] = area.min.map(|axis| axis.floor() as i32);
        let [max_x, max_y, max_z] = area.max.map(|axis| axis.floor() as i32);
        for z in min_z..=max_z {
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    if world.block_state(level, [x, y, z]).block().shape_rule() == ShapeRule::BubbleColumn {
                        self.inside_block((world, level), [x, y, z], effects);
                    }
                }
            }
        }
    }

    fn apply_block_effects_for(
        &mut self,
        (world, level, store): (&World, usize, Option<&Entities>),
        old_position: [f64; 3],
        (movements, accumulate): (&[Movement], bool),
        effects: &mut Vec<Effect>,
    ) {
        let size = self.size();
        let context = self.collision_context();
        let around = Surroundings {
            world,
            level,
            place: Place { world, level, size },
            context: &context,
            mob_griefing: world.rules.boolean(MOB_GRIEFING),
            peaceful: false,
        };
        let mut memo = self.body.inside_memo.take();
        let survey = survey(&self.body, &around, movements, Some(&mut memo), accumulate);
        self.body.inside_memo = memo;
        let mut insider = EntityInsider { entity: self, old_position, place: mob::Place { world, level, store }, effects };
        apply_block_effects(&mut insider, &around, survey);
    }

    pub fn collision_context(&self) -> CollisionContext {
        self.collider().context(self.body.fall_distance, self.body.position[1])
    }

    pub fn collider(&self) -> Collider {
        let mut collider = Collider { falling_block: matches!(self.behavior, Behavior::Falling(_)), ..Collider::default() };
        if let Behavior::Mob(mob) = &self.behavior {
            collider.living = true;
            let boots = mob.equipment.get(EquipmentSlot::Feet).is_some_and(|stack| Some(stack.item) == calcite_data::entry_id(ITEM_REGISTRY, LEATHER_BOOTS));
            collider.walks_on_powder_snow = boots || calcite_data::walks_on_powder_snow(self.kind);
            collider.held_item = mob.equipment.get(EquipmentSlot::MainHand).map(|stack| stack.item);
            collider.stands_on_lava = matches!(&mob.kind, mob::MobKind::Nether(nether) if nether.stands_on_lava());
        }
        collider
    }

    pub fn climbs_out_of_powder_snow(&self, level: &Level) -> bool {
        if !(self.was_in_powder_snow || self.in_powder_snow) || !calcite_data::walks_on_powder_snow(self.kind) {
            return false;
        }
        let [x, y, z] = self.body.block_position();
        let above = [x, y + 1, z];
        let state = level.block(above);
        Some(state.block()) == Block::from_name(POWDER_SNOW) || block_collision_shape(state, level, above).same(&VoxelShape::empty())
    }

    pub fn can_freeze(&self) -> bool {
        if calcite_data::freeze_immune(self.kind) || self.on_fire() || mob::never_freezes(self.kind) || mob::sulfur_swallowed(self) {
            return false;
        }
        !self.wearing_freeze_immune_wearables()
    }

    fn wearing_freeze_immune_wearables(&self) -> bool {
        let Behavior::Mob(mob) = &self.behavior else {
            return false;
        };
        let tags = tags();
        let wearables = tags.get(ITEM_TAGS, FREEZE_IMMUNE_WEARABLES);
        ARMOR_SLOTS.iter().any(|slot| {
            mob.equipment.get(*slot).is_some_and(|stack| wearables.is_some_and(|items| items.contains(&stack.item)))
        })
    }

    pub fn freezing_in_powder_snow(&self) -> bool {
        self.in_powder_snow && !self.wearing_freeze_immune_wearables()
    }

    pub fn projectile_fire(&self) -> Option<bool> {
        matches!(self.behavior, Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Hook(_)).then(|| self.on_fire())
    }

    pub fn on_fire(&self) -> bool {
        if let Some(charged) = mob::state(self).and_then(|mob| mob.kind.on_fire_override(&self.data)) {
            return charged;
        }
        if let Behavior::Projectile(projectile) = &self.behavior
            && projectile.throwable.never_burns()
        {
            return false;
        }
        !self.fire_immune() && self.fire_ticks > 0
    }
}

impl Insider for EntityInsider<'_> {
    fn loose_item(&self) -> bool {
        matches!(&self.entity.behavior, Behavior::Item(item) if !item.stack.is_empty())
    }

    fn boat(&self) -> bool {
        matches!(self.entity.behavior, Behavior::Boat(_))
    }

    fn simulates_movement(&self) -> bool {
        super::boat::state(self.entity).is_none_or(|boat| !boat.controlled)
    }

    fn above_bubble_column(&mut self, drag_down: bool) -> Option<bool> {
        super::boat::above_bubble_column(self.entity, drag_down)
    }

    fn reports_entered(&self, state: calcite_data::BlockState) -> bool {
        portal_kind(state) == Some(PortalKind::Gateway) && super::pearls::pearl_owner(self.entity).is_some()
    }

    fn ignores_bubble_columns(&self) -> bool {
        matches!(self.entity.behavior, Behavior::Arrow(_)) && super::arrow::in_ground(&self.entity.data)
    }

    fn pushes_projectile(&mut self, above: bool, drag_down: bool) -> bool {
        let pearl = super::pearls::is_pearl(self.entity);
        if pearl || !matches!(self.entity.behavior, Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Hook(_)) {
            return false;
        }
        self.entity.body.delta[1] += match (above, drag_down) {
            (true, true) | (false, true) => PROJECTILE_DRAG,
            (true, false) => PROJECTILE_PUSH_ABOVE,
            (false, false) => PROJECTILE_PUSH_INSIDE,
        };
        true
    }

    fn kind(&self) -> usize {
        self.entity.kind
    }

    fn living(&self) -> bool {
        matches!(self.entity.behavior, Behavior::Mob(_))
    }

    fn player(&self) -> bool {
        false
    }

    fn alive(&self) -> bool {
        !self.entity.removed && mob::state(self.entity).is_none_or(|_| mob::health(&self.entity.data) > 0.0)
    }

    fn body(&self) -> &Body {
        &self.entity.body
    }

    fn body_mut(&mut self) -> &mut Body {
        &mut self.entity.body
    }

    fn width(&self) -> f32 {
        self.entity.size().width
    }

    fn old_position(&self) -> [f64; 3] {
        self.old_position
    }

    fn known_movement(&self) -> [f64; 3] {
        self.entity.body.delta
    }

    fn fire_ticks(&self) -> i32 {
        self.entity.fire_ticks
    }

    fn set_fire_ticks(&mut self, ticks: i32) {
        self.entity.fire_ticks = ticks;
    }

    fn burning_time(&self) -> f64 {
        mob::state(self.entity)
            .map_or(1.0, |mob| mob.living.attributes.value(calcite_data::attribute_ids::BURNING_TIME))
    }

    fn fire_immune(&self) -> bool {
        self.entity.fire_immune()
    }

    fn on_fire(&self) -> bool {
        self.entity.on_fire()
    }

    fn fire_immune_ticks(&self) -> i32 {
        0
    }

    fn ticks_frozen(&self) -> i32 {
        self.entity.data.int(TICKS_FROZEN)
    }

    fn set_ticks_frozen(&mut self, ticks: i32) {
        self.entity.data.set(TICKS_FROZEN, EntityValue::Int(ticks));
    }

    fn can_freeze(&self) -> bool {
        self.entity.can_freeze()
    }

    fn set_in_powder_snow(&mut self) {
        self.entity.in_powder_snow = true;
    }

    fn hurt(&mut self, source: &DamageSource, amount: f32) -> bool {
        match self.entity.behavior {
            Behavior::Mob(_) => mob::hurt(self.entity, source, amount, &self.place, self.effects),
            Behavior::Boat(_) | Behavior::Minecart(_) => super::vehicle::hurt(self.entity, source, amount, &super::vehicle::VehicleHurt::of(&self.place.world.rules), self.effects),
            _ => {
                let hurt = self.entity.hurt_object_noting(source, amount, self.effects);
                if hurt && self.entity.removed {
                    self.effects.push(Effect::Discard);
                }
                hurt
            }
        }
    }

    fn silent(&self) -> bool {
        self.entity.data.boolean(SILENT)
    }

    fn extinguish_cooldown(&self) -> i32 {
        self.entity.extinguish_cooldown
    }

    fn set_extinguish_cooldown(&mut self, ticks: i32) {
        self.entity.extinguish_cooldown = ticks;
    }

    fn sound_source(&self) -> i32 {
        super::landing::sound_source(self.entity)
    }

    fn next_float(&mut self) -> f32 {
        self.entity.random.next_float()
    }

    fn stepping_carefully(&self) -> bool {
        super::mob::stepping_carefully(self.entity)
    }

    fn lava_hurt_sound(&self) -> bool {
        match &self.entity.behavior {
            Behavior::Item(item) => item.health <= 0 || self.entity.tick_count % LAVA_SOUND_PERIOD == 0,
            _ => true,
        }
    }

    fn weaving(&self) -> bool {
        mob::state(self.entity).is_some_and(|mob| mob.living.effects.has(WEAVING))
    }

    fn held_by_webs(&self) -> bool {
        mob::held_by_webs(self.entity)
    }

    fn held_by_powder_snow(&self) -> bool {
        !mob::is_frostbite(self.entity)
    }

    fn ignores_block_triggers(&self) -> bool {
        self.entity.ignores_block_triggers()
    }

    fn held_by_blocks(&self) -> bool {
        !mob::is_wither(self.entity)
    }

    fn invulnerable_to(&self, source: &DamageSource) -> bool {
        mob::invulnerable_to(self.entity, source, &self.place)
    }

    fn add_effect(&mut self, effect: EffectInstance) {
        mob::add_effect(self.entity, effect, self.effects);
    }

    fn visited_fluid(&mut self, kind: FluidType) {
        self.entity.wetness.contact.visited_during_movement(kind);
    }

    fn accumulate_fall(&mut self, movement_y: f64, pos: [i32; 3]) {
        if !self.entity.body.authoritative() {
            return;
        }
        let multiplier = self.entity.wetness.contact.fall_distance_multiplier();
        let landing = self.entity.body.accumulate_fall(movement_y, multiplier, pos);
        let delta_y = self.entity.body.delta[1];
        if let Some(boat) = super::boat::state_mut(self.entity) {
            boat.last_yd = delta_y;
        }
        if let Some(landing) = landing {
            super::landing::land(self.entity, &landing, &self.place, self.effects);
        }
    }

    fn poison_bee(&mut self) {
        let poisoned = matches!(&self.entity.behavior, Behavior::Mob(mob) if mob.living.effects.get(POISON).is_some());
        if !poisoned {
            mob::add_effect(self.entity, EffectInstance::new(POISON, BEE_POISON_TICKS, 0, false, true), self.effects);
        }
    }

    fn vibration_source(&self) -> Source {
        vibration_source(self.entity)
    }

    fn outcome(&mut self, outcome: Outcome) {
        let effects_slide = matches!(self.entity.behavior, Behavior::Mob(_) | Behavior::Tnt(_) | Behavior::Boat(_) | Behavior::Minecart(_));
        match outcome {
            Outcome::Sound(sound, source) => self.effects.push(Effect::Sound(sound, source)),
            Outcome::HoneySlide(..) if !effects_slide => {}
            Outcome::SlidDown(_) => {}
            Outcome::Portal(pos, state, cursor) => {
                let level = &self.place.world.levels[self.place.level];
                self.entity.portal_inside((pos, cursor), state, level, self.effects);
            }
            other => self.effects.push(Effect::Inside(other)),
        }
    }
}
