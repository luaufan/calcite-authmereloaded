use calcite_ai::brain::mobs::piglin::PiglinSound;
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::entity_data_ids::{ABSTRACT_PIGLIN_DATA_IMMUNE_TO_ZOMBIFICATION, PIGLIN_DATA_BABY_ID, PIGLIN_DATA_IS_DANCING};
use calcite_data::env_ids::PIGLINS_ZOMBIFY;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::ageable::in_item_tag;
use super::super::equipment::MobEquipment;
use super::super::interact::held_is;
use super::super::living::no_ai;
use super::super::simple_container::SimpleContainer;
use super::super::voice::{Voice, sound_id};
use crate::game::entities::Entities;
use crate::game::entities::data::SynchedData;
use crate::game::play::attributes::Attributes;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;
use crate::world::Level;

pub const PIGLIN: &str = "minecraft:piglin";
pub const CLASS_NAME: &str = "Piglin";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.49, height: 0.98, eye_height: 0.78 };
pub const BABY_VEHICLE_ATTACHMENT: [f64; 3] = [0.0, 0.1875, 0.0];
pub const EXPERIENCE: i32 = 5;
pub const CONVERSION_TIME: i32 = 300;
pub const BABY_CHANCE: f32 = 0.2;
pub const CROSSBOW_CHANCE: f32 = 0.5;
pub const SPEAR_ODDS: i32 = 10;
pub const ARMOR_CHANCE: f32 = 0.1;
pub const NAUSEA_TICKS: i32 = 200;
const TOP_PASSENGER_DEPTH: i32 = 3;
pub const BARTERING_ITEM: &str = "minecraft:gold_ingot";
pub const GOLD_NUGGET: &str = "minecraft:gold_nugget";
pub const CROSSBOW: &str = "minecraft:crossbow";
pub const GOLDEN_SWORD: &str = "minecraft:golden_sword";
pub const GOLDEN_SPEAR: &str = "minecraft:golden_spear";
pub const BARTERING_TABLE: &str = "minecraft:gameplay/piglin_bartering";
pub const ARMOR: [(EquipmentSlot, &str); 4] = [
    (EquipmentSlot::Head, "minecraft:golden_helmet"),
    (EquipmentSlot::Chest, "minecraft:golden_chestplate"),
    (EquipmentSlot::Legs, "minecraft:golden_leggings"),
    (EquipmentSlot::Feet, "minecraft:golden_boots"),
];
const INVENTORY_SIZE: usize = 8;
const BABY_SPEED: &str = "minecraft:baby";
const BABY_SPEED_BONUS: f32 = 0.2;
const ADD_MULTIPLIED_BASE: u8 = 1;
const LOVED: &str = "minecraft:piglin_loved";
const FOOD: &str = "minecraft:piglin_food";
const IGNORED_BY_BABIES: &str = "minecraft:ignored_by_piglin_babies";
const REPELLENTS: &str = "minecraft:piglin_repellents";
const SAFE_ARMOR: &str = "minecraft:piglin_safe_armor";
const PREFERRED_WEAPONS: &str = "minecraft:piglin_preferred_weapons";
const PREVENT_ARMOR_CHANGE: &str = "minecraft:prevent_armor_change";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;

pub struct Piglin {
    pub baby: bool,
    pub cannot_hunt: bool,
    pub inventory: SimpleContainer,
    pub time_in_overworld: i32,
    pub ambient: Option<PiglinSound>,
}

impl Default for Piglin {
    fn default() -> Piglin {
        Piglin {
            baby: false,
            cannot_hunt: false,
            inventory: SimpleContainer::new(INVENTORY_SIZE),
            time_in_overworld: 0,
            ambient: Some(PiglinSound::Ambient),
        }
    }
}

pub fn seat(store: &Entities, baby: bool, vehicle: i32) -> i32 {
    if !baby || !store.get(vehicle).is_some_and(super::is_hoglin) {
        return vehicle;
    }
    top_passenger(store, vehicle, TOP_PASSENGER_DEPTH)
}

fn top_passenger(store: &Entities, vehicle: i32, counter: i32) -> i32 {
    match store.get(vehicle).and_then(|carrier| carrier.passengers.first()) {
        Some(&first) if counter != 1 => top_passenger(store, first, counter - 1),
        _ => vehicle,
    }
}

pub fn is_loved(stack: &ItemStack) -> bool {
    !stack.is_empty() && in_item_tag(stack.item, LOVED)
}

pub fn is_food(stack: &ItemStack) -> bool {
    !stack.is_empty() && in_item_tag(stack.item, FOOD)
}

pub fn is_barter_currency(stack: &ItemStack) -> bool {
    held_is(stack, BARTERING_ITEM)
}

pub fn is_repellent_item(stack: &ItemStack) -> bool {
    !stack.is_empty() && in_item_tag(stack.item, REPELLENTS)
}

pub fn is_safe_armor(stack: &ItemStack) -> bool {
    !stack.is_empty() && in_item_tag(stack.item, SAFE_ARMOR)
}

pub fn can_use_non_melee_weapon(stack: &ItemStack) -> bool {
    held_is(stack, CROSSBOW) || stack.is_kinetic_weapon()
}

pub fn immune_to_zombification(data: &SynchedData) -> bool {
    data.boolean(ABSTRACT_PIGLIN_DATA_IMMUNE_TO_ZOMBIFICATION)
}

pub fn converting(data: &SynchedData, level: &Level, position: [f64; 3]) -> bool {
    !immune_to_zombification(data) && !no_ai(data) && level.attribute_flag(PIGLINS_ZOMBIFY, position)
}

pub fn dancing(data: &SynchedData) -> bool {
    data.boolean(PIGLIN_DATA_IS_DANCING)
}

fn preferred(stack: &ItemStack, baby: bool) -> bool {
    !baby && !stack.is_empty() && in_item_tag(stack.item, PREFERRED_WEAPONS)
}

fn wanted(stack: &ItemStack, baby: bool) -> bool {
    is_loved(stack) || preferred(stack, baby)
}

pub fn can_replace(equipment: &MobEquipment, attributes: &Attributes, new: &ItemStack, slot: EquipmentSlot, baby: bool) -> bool {
    let Some(current) = equipment.get(slot) else {
        return true;
    };
    if current.has_enchantment_effect(PREVENT_ARMOR_CHANGE) {
        return false;
    }
    match (wanted(new, baby), wanted(current, baby)) {
        (true, false) => true,
        (false, true) => false,
        _ => equipment.can_replace(attributes, new, slot, (!baby).then_some(PREFERRED_WEAPONS)),
    }
}

impl Piglin {
    pub fn set_baby(&mut self, baby: bool, data: &mut SynchedData, attributes: &mut Attributes) {
        self.baby = baby;
        data.set(PIGLIN_DATA_BABY_ID, EntityValue::Bool(baby));
        attributes.remove_modifier(MOVEMENT_SPEED, BABY_SPEED);
        if baby {
            attributes.replace_modifier(MOVEMENT_SPEED, BABY_SPEED, f64::from(BABY_SPEED_BONUS), ADD_MULTIPLIED_BASE);
        }
    }

    pub fn wants_to_pick_up(&self, stack: &ItemStack, memories: Option<&calcite_ai::brain::Memories>, off_hand: Option<&ItemStack>, can_replace: bool) -> bool {
        let has = |kind| memories.is_some_and(|memories| memories.has(kind));
        let not_holding_loved = off_hand.is_none_or(|held| !is_loved(held));
        if self.baby && in_item_tag(stack.item, IGNORED_BY_BABIES) || is_repellent_item(stack) {
            return false;
        }
        if has(calcite_ai::brain::MemoryKind::AdmiringDisabled) && has(calcite_ai::brain::MemoryKind::AttackTarget) {
            return false;
        }
        if is_barter_currency(stack) {
            return not_holding_loved;
        }
        let space = self.inventory.can_add(stack);
        if held_is(stack, GOLD_NUGGET) {
            return space;
        }
        if is_food(stack) {
            return !has(calcite_ai::brain::MemoryKind::AteRecently) && space;
        }
        if is_loved(stack) { not_holding_loved && space } else { can_replace }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("IsImmuneToZombification", Tag::Byte(i8::from(immune_to_zombification(data))));
        put("TimeInOverworld", Tag::Int(self.time_in_overworld));
        put("IsBaby", Tag::Byte(i8::from(self.baby)));
        put("CannotHunt", Tag::Byte(i8::from(self.cannot_hunt)));
        put("Inventory", self.inventory.save());
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        data.set(ABSTRACT_PIGLIN_DATA_IMMUNE_TO_ZOMBIFICATION, EntityValue::Bool(tag.boolean("IsImmuneToZombification").unwrap_or(false)));
        self.time_in_overworld = tag.int("TimeInOverworld").unwrap_or(0);
        self.set_baby(tag.boolean("IsBaby").unwrap_or(false), data, attributes);
        self.cannot_hunt = tag.boolean("CannotHunt").unwrap_or(false);
        self.inventory = SimpleContainer::new(INVENTORY_SIZE);
        self.inventory.load(tag.list("Inventory").unwrap_or_default());
    }
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Hurt => "minecraft:entity.piglin.hurt",
        Voice::Death => "minecraft:entity.piglin.death",
        Voice::Ambient | Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn sound_name(sound: PiglinSound) -> &'static str {
    match sound {
        PiglinSound::Angry => "minecraft:entity.piglin.angry",
        PiglinSound::Retreat => "minecraft:entity.piglin.retreat",
        PiglinSound::Admiring => "minecraft:entity.piglin.admiring_item",
        PiglinSound::Celebrate => "minecraft:entity.piglin.celebrate",
        PiglinSound::Jealous => "minecraft:entity.piglin.jealous",
        PiglinSound::Ambient => "minecraft:entity.piglin.ambient",
    }
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id("minecraft:entity.piglin.step").into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}
