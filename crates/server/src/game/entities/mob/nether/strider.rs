use calcite_ai::{
    BreedGoal, FollowParentGoal, LavaSeekerView, LookAtKinGoal, LookAtPlayerGoal, PanicGoal, RandomLookAroundGoal, RandomStrollGoal,
    StriderGoToLavaGoal, TemptGoal,
};
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::entity_data_ids::{STRIDER_DATA_BOOST_TIME, STRIDER_DATA_SUFFOCATING};
use calcite_data::{BlockState, FluidType, tags};
use calcite_items::EquipmentSlot;
use calcite_pathfinding::{BlockPathTypes, NavigationKind, PathComputationType, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::living::no_ai;
use super::super::navigation::Navigation;
use super::super::steering::ItemSteering;
use super::super::view::MobCtx;
use super::super::voice::{Voice, sound_effect, sound_id};
use super::super::{MobState, mob_mut};
use super::Nether;
use crate::game::entities::Entities;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Place, StepSound};
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;
use crate::world::World;

pub const STRIDER: &str = "minecraft:strider";
pub const CLASS_NAME: &str = "Strider";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.45, height: 0.85, eye_height: 0.4375 };
pub const STRIDE: f32 = 0.6;
pub const BOOST_SLOT: u8 = STRIDER_DATA_BOOST_TIME;
const PANIC_SPEED: f64 = 1.65;
const BREED_SPEED: f64 = 1.0;
const TEMPT_SPEED: f64 = 1.4;
const LAVA_SPEED: f64 = 1.0;
const FOLLOW_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 1.0;
const STROLL_INTERVAL: i32 = 60;
const LOOK_DISTANCE: f32 = 8.0;
const TEMPT_GOAL: usize = 2;
const HAPPY_ONE_IN: i32 = 140;
const RETREAT_ONE_IN: i32 = 60;
const FOOD: &str = "minecraft:strider_food";
const TEMPT_ITEMS: &str = "minecraft:strider_tempt_items";
const WARM_BLOCKS: &str = "minecraft:strider_warm_blocks";
const BLOCK_REGISTRY: &str = "minecraft:block";
const LAVA: &str = "minecraft:lava";
const SUFFOCATING: &str = "minecraft:suffocating";
const SUFFOCATING_AMOUNT: f64 = -0.34_f32 as f64;
const ADD_MULTIPLIED_BASE: u8 = 1;
const LEGACY_ON_OFFSET: f32 = 0.2;
const LIQUID_TOP: f64 = 0.5;
const ABOVE_TOLERANCE: f64 = 1.0e-5_f32 as f64;
const SINKING_DRAG: f64 = 0.5;
const RISE: f64 = 0.05;
const LAVA_WALK_VALUE: f32 = 10.0;
const STEP_VOLUME: f32 = 1.0;
const STEP_PITCH: f32 = 1.0;
const EAT_VOLUME: f32 = 1.0;
const EAT_PITCH: f32 = 1.0;
const EAT_PITCH_SPREAD: f32 = 0.2;
const HAPPY: &str = "minecraft:entity.strider.happy";
const RETREAT: &str = "minecraft:entity.strider.retreat";
const AMBIENT: &str = "minecraft:entity.strider.ambient";
const HURT: &str = "minecraft:entity.strider.hurt";
const DEATH: &str = "minecraft:entity.strider.death";
const STEP: &str = "minecraft:entity.strider.step";
const STEP_LAVA: &str = "minecraft:entity.strider.step_lava";
const EAT: &str = "minecraft:entity.strider.eat";
const SADDLE: &str = "minecraft:entity.strider.saddle";

#[derive(Default)]
pub struct Strider {
    pub animal: Animal,
    pub steering: ItemSteering,
    pub in_lava: bool,
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Strider, &mob.living);
    mob.navigation.stands_on_lava = true;
    let malus = &mut mob.navigation.malus;
    malus.set(PathType::Water, -1.0);
    malus.set(PathType::Lava, 0.0);
    malus.set(PathType::FireInNeighbor, 0.0);
    malus.set(PathType::Fire, 0.0);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(PanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(3, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(|item| in_item_tag(item, TEMPT_ITEMS)), false)));
    goals.add_goal(4, Box::new(StriderGoToLavaGoal::new(LAVA_SPEED)));
    goals.add_goal(5, Box::new(FollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(7, Box::new(RandomStrollGoal::with(STROLL_SPEED, STROLL_INTERVAL, true)));
    goals.add_goal(8, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    goals.add_goal(9, Box::new(LookAtKinGoal::new(LOOK_DISTANCE)));
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn equip_sound(slot: EquipmentSlot) -> Option<u32> {
    (slot == EquipmentSlot::Saddle).then(|| sound_id(SADDLE))
}

fn tempted(mob: &MobState) -> bool {
    mob.selectors.goals.len() > TEMPT_GOAL && mob.selectors.goals.is_running(TEMPT_GOAL)
}

pub fn voice(mob: &MobState, voice: Voice) -> Option<u32> {
    match voice {
        Voice::Ambient => (!mob.panicking && !tempted(mob)).then(|| sound_id(AMBIENT)),
        Voice::Hurt => Some(sound_id(HURT)),
        Voice::Death => Some(sound_id(DEATH)),
        Voice::Eat | Voice::Step => None,
    }
}

pub fn step_sound(in_lava: bool) -> StepSound {
    StepSound::Fixed { sound: sound_id(if in_lava { STEP_LAVA } else { STEP }).into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}

pub fn walk_target_value(level: &dyn SpawnView, block: [i32; 3]) -> f32 {
    if level.block(block).fluid().is_lava() { LAVA_WALK_VALUE } else { 0.0 }
}

pub fn walk_target_value_in_lava(level: &dyn SpawnView, block: [i32; 3]) -> f32 {
    if level.block(block).fluid().is_lava() { LAVA_WALK_VALUE } else { f32::NEG_INFINITY }
}

fn warm(state: BlockState) -> bool {
    tags().get(BLOCK_REGISTRY, WARM_BLOCKS).is_some_and(|blocks| blocks.contains(&u32::from(state.block().id())))
}

pub fn suffocating(entity: &Entity) -> bool {
    entity.data.boolean(STRIDER_DATA_SUFFOCATING)
}

fn set_suffocating(entity: &mut Entity, suffocating: bool) {
    entity.data.set(STRIDER_DATA_SUFFOCATING, EntityValue::Bool(suffocating));
    let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
    if suffocating {
        attributes.add_or_update_transient_modifier(MOVEMENT_SPEED, SUFFOCATING, SUFFOCATING_AMOUNT, ADD_MULTIPLIED_BASE);
    } else {
        attributes.remove_modifier(MOVEMENT_SPEED, SUFFOCATING);
    }
}

fn chance_sound(entity: &mut Entity) -> Option<&'static str> {
    let mob = mob_mut(&mut entity.behavior);
    if tempted(mob) && entity.random.next_int_bounded(HAPPY_ONE_IN) == 0 {
        return Some(HAPPY);
    }
    let mob = mob_mut(&mut entity.behavior);
    (mob.panicking && entity.random.next_int_bounded(RETREAT_ONE_IN) == 0).then_some(RETREAT)
}

pub fn tick_start(entity: &mut Entity, store: &Entities, world: &World, level: usize, effects: &mut Vec<Effect>) {
    if let Some(sound) = chance_sound(entity) {
        let position = entity.body.position;
        let Entity { data, random, behavior, .. } = entity;
        let voicing = mob_mut(behavior).voicing();
        effects.extend(sound_effect(data, random, position, sound_id(sound), &voicing));
    }
    if no_ai(&entity.data) {
        return;
    }
    let inside = world.block_state(level, entity.body.block_position());
    let place = Place { world, level, size: entity.size() };
    let on = world.block_state(level, entity.body.on_pos_below(&place, LEGACY_ON_OFFSET));
    let in_warm_blocks = warm(inside) || warm(on) || entity.fluid_height(FluidType::is_lava) > 0.0;
    let on_warm_strider = entity.vehicle.and_then(|vehicle| store.get(vehicle)).is_some_and(|vehicle| is_strider(vehicle) && !suffocating(vehicle));
    set_suffocating(entity, !in_warm_blocks && !on_warm_strider);
}

pub fn is_strider(entity: &Entity) -> bool {
    matches!(super::nether(entity), Some(Nether::Strider(_)))
}

pub fn is_ghast(entity: &Entity) -> bool {
    matches!(super::nether(entity), Some(Nether::Ghast(_)))
}

pub fn float(entity: &mut Entity, world: &World, level: usize) {
    if !is_strider(entity) || !entity.in_lava() {
        return;
    }
    let [x, y, z] = entity.body.block_position();
    let above = entity.body.position[1] > f64::from(y) + LIQUID_TOP - ABOVE_TOLERANCE;
    if above && !world.block_state(level, [x, y + 1, z]).fluid().is_lava() {
        let place = Place { world, level, size: entity.size() };
        let context = entity.collision_context();
        entity.body.set_on_ground(&place, &context, true);
    } else {
        let [dx, dy, dz] = entity.body.delta;
        entity.body.delta = [dx * SINKING_DRAG, dy * SINKING_DRAG + RISE, dz * SINKING_DRAG];
    }
}

pub fn eat_sound(entity: &mut Entity) -> Option<Effect> {
    if entity.data.boolean(SILENT) {
        return None;
    }
    let pitch = EAT_PITCH + (entity.random.next_float() - entity.random.next_float()) * EAT_PITCH_SPREAD;
    let step = Footstep { sound: sound_id(EAT).into(), volume: EAT_VOLUME, pitch, position: entity.body.position };
    Some(Effect::Sound(step, mob_mut(&mut entity.behavior).sound_source()))
}

pub fn accepts_passenger(entity: &Entity) -> bool {
    entity.passengers.is_empty() && !entity.wetness.contact.eyes_in(FluidType::is_lava)
}

pub fn is_lava_block(state: BlockState) -> bool {
    state.block().name() == LAVA
}

impl LavaSeekerView for MobCtx<'_> {
    fn is_lava_target(&self, [x, y, z]: [i32; 3]) -> bool {
        let world = self.me.world;
        is_lava_block(world.block_state(self.me.level, [x, y, z]))
            && BlockPathTypes::current().is_pathfindable(world.block_state(self.me.level, [x, y + 1, z]), PathComputationType::Land)
    }
}
