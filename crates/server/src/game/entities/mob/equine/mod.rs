mod breed;
mod camel;
mod camel_view;
mod chest;
mod coat;
mod eating;
mod foals;
#[cfg(test)]
mod foal_parity;
mod stats;
mod falls;
mod undead;
mod zombie_rider;
mod interact;
mod llama;
mod llama_view;
mod mount;
mod riding;
mod spawning;
mod steps;
mod steed;
mod view;

use calcite_ai::{BreedGoal, FloatGoal, FollowParentGoal, LookAtPlayerGoal, MountPanicGoal, RandomLookAroundGoal, RandomStandGoal, RandomStrollGoal, RunAroundLikeCrazyGoal, TemptGoal};
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::ageable::in_item_tag;
use super::living::{health, set_health};
use super::voice::{sound_effect, sound_id};
use super::{MobKind, MobState, mob_mut};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
pub use breed::Breed;
pub use camel::{CAMEL, CAMEL_HUSK, MAX_HEAD_Y_ROT as CAMEL_MAX_HEAD_Y_ROT, SITTING_POSE as CAMEL_SITTING_POSE, Seat as CamelSeat, dimensions as camel_dimensions, hurt as camel_hurt, refuses_to_move as camel_refuses_to_move, rider_seat as camel_seat, tick as camel_tick, travel_input as camel_travel_input, hold_ridden_rotation as hold_camel_rotation, pose_tick_of as camel_pose_tick, set_pose_state as set_camel_pose};
pub use camel_view::{after_brain as camel_after_brain, controls as camel_controls, make_brain as make_camel_brain};
pub use chest::{chest_sound, columns, drop_inventory, set_slot as set_steed_slot, slot_items as steed_slots, takes_dispensed_chest, CHEST_SLOT};
pub use interact::interact;
pub use zombie_rider::FRESH_STEED_VIEW;
pub use mount::{mount_alive, mount_facts, mount_items, set_mount_gear, set_mount_items};
pub use riding::{controller, handle_start_jump};
pub use steed::{Steed, tamed};
pub use view::{SteedCtx, can_mate, shares_partners};
pub use spawning::finalize;
pub use coat::{coat_name, set_coat};
pub use foals::{Foal, Parent, draw_foal, pass_on};
pub use falls::cause_fall_damage;
pub use steps::step_sounds;
pub use llama::{despawn_due as trader_llama_despawn_due, LEASH_SPEED, LLAMA, Pack, TRADER_LLAMA, apply_variant as apply_llama_variant, variant_name as llama_variant_name};
pub use llama_view::{Spit, is_wandering_trader};
pub use undead::{Trap, TrapSpring, arm_trap, can_be_leashed, disarm, load_trap, tame_adult, swim_sound, touched, trap_expired};

pub const HORSE: &str = "minecraft:horse";
pub const MAX_CLUSTER_SIZE: i32 = 6;
pub const DONKEY: &str = "minecraft:donkey";
pub const MULE: &str = "minecraft:mule";
pub const SKELETON_HORSE: &str = "minecraft:skeleton_horse";
pub const ZOMBIE_HORSE: &str = "minecraft:zombie_horse";
pub const AMBIENT_INTERVAL: i32 = 400;
pub const SKELETON_WATER_SLOW_DOWN: f32 = 0.96;
pub const SOUND_VOLUME: f32 = 0.8;
const HORSE_TEMPT_ITEMS: &str = "minecraft:horse_tempt_items";
const TAIL_ODDS: i32 = 200;
const HEAL_ODDS: i32 = 900;
const GRAZE_ODDS: i32 = 300;
const STAND_ODDS: i32 = 3;
const GRASS_BLOCK: &str = "minecraft:grass_block";
const VARIANT: &str = "Variant";
const SADDLE_SOUND: &str = "minecraft:entity.horse.saddle";
const CRAZY_SPEED: f64 = 1.2;
const BREED_SPEED: f64 = 1.0;
const FOLLOW_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.7;
const LOOK_DISTANCE: f32 = 6.0;
const PANIC_SPEED: f64 = 1.2;
const RIDER_RISE: f64 = 0.15;
const RIDER_BACK: f64 = -0.7;
const TEMPT_SPEED: f64 = 1.25;

pub struct Equine {
    pub breed: Breed,
    pub animal: super::ageable::Animal,
    pub steed: Steed,
    pub trap: Trap,
    pub pack: Pack,
    pub camel: camel::Camel,
}

impl Equine {
    pub fn create(name: &str) -> Option<Equine> {
        let breed = Breed::of_name(name)?;
        let mut animal = super::ageable::Animal::default();
        animal.ageable.never_grows = breed.undead();
        animal.ageable.never_baby = breed == Breed::CamelHusk;
        Some(Equine { breed, animal, steed: Steed::default(), trap: Trap::default(), pack: Pack::default(), camel: camel::Camel::default() })
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.steed.save(data, self.breed.always_tame() || tamed(data), put);
        match self.breed {
            Breed::Horse => put(VARIANT, Tag::Int(data.int(calcite_data::entity_data_ids::HORSE_DATA_ID_TYPE_VARIANT))),
            Breed::Donkey | Breed::Mule => chest::save(&self.steed, data, put),
            Breed::Llama | Breed::TraderLlama => {
                chest::save(&self.steed, data, put);
                llama::save(self.breed, &self.pack, data, put);
            }
            Breed::Skeleton => self.trap.save(put),
            Breed::Zombie => {}
            Breed::Camel | Breed::CamelHusk => camel::save(data, put),
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.steed.load(tag, data);
        match self.breed {
            Breed::Horse => {
                let variant = tag.int(VARIANT).unwrap_or(0);
                data.set(calcite_data::entity_data_ids::HORSE_DATA_ID_TYPE_VARIANT, calcite_protocol::play::EntityValue::Int(variant));
            }
            Breed::Donkey | Breed::Mule => chest::load(&mut self.steed, tag, data, self.breed.chest_columns(0)),
            Breed::Llama | Breed::TraderLlama => {
                llama::load_strength(tag, data);
                chest::load(&mut self.steed, tag, data, self.breed.chest_columns(llama::strength(data)));
                llama::load(self.breed, &mut self.pack, tag, data);
            }
            Breed::Skeleton | Breed::Zombie => {}
            Breed::Camel | Breed::CamelHusk => camel::load(tag, data),
        }
    }
}

pub fn equine(entity: &Entity) -> Option<&Equine> {
    match &super::state(entity)?.kind {
        MobKind::Equine(equine) => Some(equine),
        _ => None,
    }
}

pub fn steed_of(behavior: &mut Behavior) -> &mut Steed {
    match &mut mob_mut(behavior).kind {
        MobKind::Equine(equine) => &mut equine.steed,
        _ => unreachable!("only equines have a steed"),
    }
}

pub fn steed_mut(entity: &mut Entity) -> &mut Steed {
    steed_of(&mut entity.behavior)
}

pub fn breed_of(entity: &Entity) -> Breed {
    equine(entity).expect("only equines have a breed").breed
}

pub fn is_food_item(breed: Breed, item: u32) -> bool {
    in_item_tag(item, breed.food_tag())
}

fn is_food(entity: &Entity, stack: &ItemStack) -> bool {
    !stack.is_empty() && is_food_item(breed_of(entity), stack.item)
}

fn tempts(item: u32) -> bool {
    in_item_tag(item, HORSE_TEMPT_ITEMS)
}

pub fn register_goals(mob: &mut MobState) {
    let MobKind::Equine(equine) = &mob.kind else {
        return;
    };
    let breed = equine.breed;
    if breed.llama() {
        llama::register_goals(mob, breed);
        return;
    }
    if breed.camel() {
        camel_view::constructed(mob);
        return;
    }
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(RunAroundLikeCrazyGoal::new(CRAZY_SPEED)));
    goals.add_goal(2, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(4, Box::new(FollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(6, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(7, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    goals.add_goal(9, Box::new(RandomStandGoal::new(AMBIENT_INTERVAL)));
    match breed {
        Breed::Skeleton => {}
        Breed::Zombie => {
            goals.add_goal(0, Box::new(FloatGoal::new()));
            mob.navigation.path.set_can_float(true);
            goals.add_goal(3, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(|item: u32| is_food_item(Breed::Zombie, item)), false)));
        }
        Breed::Llama | Breed::TraderLlama | Breed::Camel | Breed::CamelHusk => {}
        Breed::Horse | Breed::Donkey | Breed::Mule => {
            goals.add_goal(0, Box::new(FloatGoal::new()));
            mob.navigation.path.set_can_float(true);
            goals.add_goal(1, Box::new(MountPanicGoal::new(PANIC_SPEED)));
            goals.add_goal(3, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(tempts), false)));
        }
    }
}

pub fn stand_if_possible(entity: &mut Entity) {
    if !breed_of(entity).rears() {
        return;
    }
    let Entity { data, behavior, .. } = entity;
    steed_of(behavior).set_standing(data);
}

pub fn make_mad(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if steed::standing(&entity.data) {
        return;
    }
    let baby = mob_mut(&mut entity.behavior).baby();
    let breed = breed_of(entity);
    stand_if_possible(entity);
    let Entity { data, behavior, random, body, .. } = entity;
    let Some(sound) = breed.angry_sound(baby) else {
        return;
    };
    let voicing = mob_mut(behavior).voicing();
    effects.extend(sound_effect(data, random, body.position, sound, &voicing));
}

pub fn ai_step_start(entity: &mut Entity) {
    if equine(entity).is_none() {
        return;
    }
    if entity.random.next_int_bounded(TAIL_ODDS) == 0 {
        steed_mut(entity).tail_counter = 1;
    }
}

pub fn ai_step_end(entity: &mut Entity, (world, level): (&crate::world::World, usize), alive: bool) {
    if equine(entity).is_none() || !alive {
        return;
    }
    let death_time = mob_mut(&mut entity.behavior).living.death_time;
    if entity.random.next_int_bounded(HEAL_ODDS) == 0 && death_time == 0 {
        let Entity { data, behavior, .. } = entity;
        let current = health(data);
        if current > 0.0 {
            set_health(data, &mob_mut(behavior).living, current + 1.0);
        }
    }
    if !breed_of(entity).grazes() {
        return;
    }
    let carrying = !entity.passengers.is_empty();
    let below = entity.body.block_position();
    let Entity { data, behavior, random, .. } = entity;
    if !steed::eating(data) && !carrying && random.next_int_bounded(GRAZE_ODDS) == 0 && world.block_state(level, [below[0], below[1] - 1, below[2]]).block().name() == GRASS_BLOCK {
        steed::set_flag(data, steed::EATING, true);
    }
    steed_of(behavior).count_eating(data);
}

pub fn follow_leash_speed(entity: &Entity) -> Option<f64> {
    equine(entity)?.breed.llama().then_some(LEASH_SPEED)
}

pub fn tick_ridden(entity: &mut Entity, drives_forward: bool) {
    if equine(entity).is_none() {
        return;
    }
    let y_rot = entity.body.rotation[0];
    mob_mut(&mut entity.behavior).living.y_rot_o = y_rot;
    if !drives_forward {
        steed_mut(entity).gallop_counter = 0;
    }
}

pub fn rider_offset(entity: &Entity) -> Option<[f64; 3]> {
    if equine(entity)?.breed.llama() || equine(entity)?.breed.camel() {
        return None;
    }
    let stand = f64::from(equine(entity)?.steed.stand_anim_o);
    let scale = f64::from(super::state(entity)?.living.attributes.scale());
    let local = [0.0, RIDER_RISE * stand * scale, RIDER_BACK * stand * scale];
    Some(crate::game::entities::turned(local, entity.body.rotation[0]))
}

pub fn mount_snap(entity: &Entity) -> Option<[f32; 2]> {
    equine(entity)?;
    let living = &super::state(entity)?.living;
    let x_rot_o = if entity.tick_count == 0 { entity.body.rotation[1] } else { living.x_rot_o };
    Some([living.y_head_rot_o, x_rot_o])
}

pub fn tick_end(entity: &mut Entity) {
    if equine(entity).is_none() {
        return;
    }
    let Entity { data, behavior, .. } = entity;
    steed_of(behavior).tick(data);
}

pub fn immobile(entity: &Entity, dead: bool) -> bool {
    if equine(entity).is_none() {
        return dead;
    }
    if breed_of(entity).llama() {
        return dead || steed::eating(&entity.data);
    }
    let ridden_saddled = dead && !entity.passengers.is_empty() && super::wearing::is_saddled(entity);
    ridden_saddled || steed::eating(&entity.data) || steed::standing(&entity.data)
}

pub fn hurt_server(entity: &mut Entity) {
    if equine(entity).is_none() {
        return;
    }
    if entity.random.next_int_bounded(STAND_ODDS) == 0 {
        stand_if_possible(entity);
    }
}

pub fn equip_sound(breed: Breed, slot: calcite_items::EquipmentSlot) -> Option<u32> {
    (slot == calcite_items::EquipmentSlot::Saddle).then(|| if breed.camel() { camel::equip_sound(breed) } else { sound_id(SADDLE_SOUND) })
}

pub fn is_tamed(entity: &Entity) -> bool {
    equine(entity).is_some_and(|equine| equine.breed.always_tame()) || tamed(&entity.data)
}

pub fn on_elastic_leash_pull(entity: &mut Entity, level: &crate::world::Level, effects: &mut Vec<Effect>) {
    if equine(entity).is_none() {
        return;
    }
    steed::set_flag(&mut entity.data, steed::EATING, false);
    camel::on_elastic_leash_pull(entity, level, effects);
}

pub fn can_use_slot(entity: &Entity, slot: calcite_items::EquipmentSlot, alive: bool) -> bool {
    let baby = super::state(entity).is_some_and(MobState::baby);
    breed_of(entity).uses_every_slot() || slot != calcite_items::EquipmentSlot::Saddle || alive && !baby && is_tamed(entity)
}
