use calcite_data::effect_ids::{FREEZING, HUNGER};
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::entity_data_ids::{ZOMBIE_DATA_BABY_ID, ZOMBIE_DATA_DROWNED_CONVERSION_ID, ZOMBIE_DATA_FROSTBITE_CONVERSION_ID};
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::conversion_tracker::{ConversionTracker, TrackerRule};
use super::living::Living;
use super::voice::{Voice, sound_id};
use super::zombie_villager::ZombieVillager;
use super::zombified_piglin::{self, ZombifiedPiglin};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;

pub const ZOMBIE: &str = "minecraft:zombie";
pub const HUSK: &str = "minecraft:husk";
pub const DROWNED: &str = "minecraft:drowned";
pub const ZOMBIE_VILLAGER: &str = "minecraft:zombie_villager";
pub const FROSTBITE: &str = "minecraft:frostbite";
const BABY_SPEED: &str = "minecraft:baby";
const BABY_SPEED_BONUS: f64 = 0.5;
const ADD_MULTIPLIED_BASE: u8 = 1;
const BABY_EXPERIENCE_SCALE: f64 = 2.5;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const IS_BABY: &str = "IsBaby";
const CAN_BREAK_DOORS: &str = "CanBreakDoors";
static DROWNING: TrackerRule = TrackerRule {
    slot: ZOMBIE_DATA_DROWNED_CONVERSION_ID,
    affliction_tag: "InWaterTime",
    total_affliction: 600,
    conversion_tag: "DrownedConversionTime",
    total_conversion: 300,
};
static FREEZING_CONVERSION: TrackerRule = TrackerRule {
    slot: ZOMBIE_DATA_FROSTBITE_CONVERSION_ID,
    affliction_tag: "FreezingTime",
    total_affliction: 140,
    conversion_tag: "FrostbiteConversionTime",
    total_conversion: 300,
};
const GLOW_INK_SAC: &str = "minecraft:glow_ink_sac";
const EGGS: &str = "minecraft:eggs";
const SPEARS: &str = "minecraft:spears";
const ZOMBIE_CONVERSION_EVENT: i32 = 1040;
const HUSK_CONVERSION_EVENT: i32 = 1041;
const ZOMBIE_TO_FROSTBITE_EVENT: i32 = 1056;
const FROSTBITE_TO_ZOMBIE_EVENT: i32 = 1057;
const DROWNED_TO_ZOMBIE_EVENT: i32 = 1058;
const FROSTBITE_BITE_TICKS: i32 = 60;
const IGNITE_CHANCE: f32 = 0.3;
const IGNITE_SECONDS: i32 = 2;
const TICKS_PER_SECOND: f32 = 20.0;
const HUNGER_TICKS: i32 = 140;
const BABY_WIDTH: f32 = 0.49;
const BABY_HEIGHT: f32 = 0.98;
const ZOMBIE_BABY_EYES: f32 = 0.775;
const HUSK_BABY_EYES: f32 = 0.825;
const VILLAGER_BABY_EYES: f32 = 0.67;
const PIGLIN_BABY_EYES: f32 = 0.78;
const BABY_SEAT_HEIGHT: f64 = 0.1875;
const VILLAGER_BABY_SEAT_HEIGHT: f64 = 0.125;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breed {
    Zombie,
    Husk,
    Drowned,
    Villager,
    Piglin,
    Frostbite,
}

pub struct Zombie {
    pub breed: Breed,
    pub baby: bool,
    pub can_break_doors: bool,
    pub drowning_tracker: ConversionTracker,
    pub freezing_tracker: ConversionTracker,
    pub ranged: bool,
    pub searching_for_land: bool,
    pub villager: Option<Box<ZombieVillager>>,
    pub piglin: Option<Box<ZombifiedPiglin>>,
}

#[derive(Default)]
pub struct Hit {
    pub ignite_ticks: Option<i32>,
    pub inflicted: Option<(usize, i32)>,
    pub sound: Option<(crate::game::play::body::Footstep, i32)>,
}

pub struct Converting {
    pub into: &'static str,
    pub event: i32,
}

impl Zombie {
    pub fn new(breed: Breed) -> Zombie {
        Zombie {
            breed,
            baby: false,
            can_break_doors: false,
            drowning_tracker: ConversionTracker::new(&DROWNING),
            freezing_tracker: ConversionTracker::new(&FREEZING_CONVERSION),
            ranged: false,
            searching_for_land: false,
            villager: (breed == Breed::Villager).then(Box::default),
            piglin: (breed == Breed::Piglin).then(Box::default),
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self.breed {
            Breed::Zombie => "Zombie",
            Breed::Husk => "Husk",
            Breed::Drowned => "Drowned",
            Breed::Villager => "ZombieVillager",
            Breed::Piglin => zombified_piglin::CLASS_NAME,
            Breed::Frostbite => "Frostbite",
        }
    }

    pub fn drowned(&self) -> bool {
        self.breed == Breed::Drowned
    }

    pub fn frostbite(&self) -> bool {
        self.breed == Breed::Frostbite
    }

    pub fn baby_dimensions(&self) -> Dimensions {
        let eye_height = match self.breed {
            Breed::Zombie | Breed::Drowned | Breed::Frostbite => ZOMBIE_BABY_EYES,
            Breed::Husk => HUSK_BABY_EYES,
            Breed::Villager => VILLAGER_BABY_EYES,
            Breed::Piglin => PIGLIN_BABY_EYES,
        };
        Dimensions {
            width: BABY_WIDTH,
            height: BABY_HEIGHT,
            eye_height,
        }
    }

    pub fn baby_vehicle_attachment(&self) -> [f64; 3] {
        let height = match self.breed {
            Breed::Villager => VILLAGER_BABY_SEAT_HEIGHT,
            Breed::Zombie | Breed::Husk | Breed::Drowned | Breed::Piglin | Breed::Frostbite => BABY_SEAT_HEIGHT,
        };
        [0.0, height, 0.0]
    }

    pub fn set_baby(&mut self, data: &mut SynchedData, living: &mut Living, baby: bool) {
        self.baby = baby;
        data.set(ZOMBIE_DATA_BABY_ID, EntityValue::Bool(baby));
        living.attributes.remove_modifier(MOVEMENT_SPEED, BABY_SPEED);
        if baby {
            living.attributes.replace_modifier(MOVEMENT_SPEED, BABY_SPEED, BABY_SPEED_BONUS, ADD_MULTIPLIED_BASE);
        }
    }

    pub fn experience(&self, base: i32) -> i32 {
        if self.baby { (f64::from(base) * BABY_EXPERIENCE_SCALE) as i32 } else { base }
    }

    pub fn voice(&self, voice: Voice, in_water: bool) -> Option<u32> {
        let name = match (self.breed, voice) {
            (Breed::Zombie, Voice::Ambient) => "minecraft:entity.zombie.ambient",
            (Breed::Zombie, Voice::Hurt) => "minecraft:entity.zombie.hurt",
            (Breed::Zombie, Voice::Death) => "minecraft:entity.zombie.death",
            (Breed::Zombie, Voice::Step) => "minecraft:entity.zombie.step",
            (Breed::Husk, Voice::Ambient) => "minecraft:entity.husk.ambient",
            (Breed::Husk, Voice::Hurt) => "minecraft:entity.husk.hurt",
            (Breed::Husk, Voice::Death) => "minecraft:entity.husk.death",
            (Breed::Husk, Voice::Step) => "minecraft:entity.husk.step",
            (Breed::Drowned, Voice::Ambient) if in_water => "minecraft:entity.drowned.ambient_water",
            (Breed::Drowned, Voice::Hurt) if in_water => "minecraft:entity.drowned.hurt_water",
            (Breed::Drowned, Voice::Death) if in_water => "minecraft:entity.drowned.death_water",
            (Breed::Drowned, Voice::Ambient) => "minecraft:entity.drowned.ambient",
            (Breed::Drowned, Voice::Hurt) => "minecraft:entity.drowned.hurt",
            (Breed::Drowned, Voice::Death) => "minecraft:entity.drowned.death",
            (Breed::Drowned, Voice::Step) => "minecraft:entity.drowned.step",
            (Breed::Villager, Voice::Ambient) => "minecraft:entity.zombie_villager.ambient",
            (Breed::Villager, Voice::Hurt) => "minecraft:entity.zombie_villager.hurt",
            (Breed::Villager, Voice::Death) => "minecraft:entity.zombie_villager.death",
            (Breed::Villager, Voice::Step) => "minecraft:entity.zombie_villager.step",
            (Breed::Piglin, Voice::Ambient) => zombified_piglin::AMBIENT,
            (Breed::Piglin, Voice::Hurt) => zombified_piglin::HURT,
            (Breed::Piglin, Voice::Death) => zombified_piglin::DEATH,
            (Breed::Piglin, Voice::Step) => "minecraft:entity.zombie.step",
            (Breed::Frostbite, Voice::Ambient) => "minecraft:entity.frostbite.ambient",
            (Breed::Frostbite, Voice::Hurt) => "minecraft:entity.frostbite.hurt",
            (Breed::Frostbite, Voice::Death) => "minecraft:entity.frostbite.death",
            (Breed::Frostbite, Voice::Step) => "minecraft:entity.frostbite.step",
            (_, Voice::Eat) => return None,
        };
        Some(sound_id(name))
    }

    pub fn step_sound(&self) -> StepSound {
        StepSound::Fixed {
            sound: self.voice(Voice::Step, false).expect("zombies have a step sound").into(),
            volume: STEP_VOLUME,
            pitch: STEP_PITCH,
        }
    }

    pub fn wants_to_pick_up(&self, stack: &ItemStack, passenger: bool) -> bool {
        let item = calcite_data::registry("minecraft:item").and_then(|items| items.id_of(GLOW_INK_SAC));
        let glow_ink_refused = self.breed != Breed::Piglin && item == Some(stack.item as usize);
        if glow_ink_refused || self.drowned() && super::ageable::in_item_tag(stack.item, SPEARS) {
            return false;
        }
        !(self.baby && passenger && super::ageable::in_item_tag(stack.item, EGGS))
    }

    pub fn on_hit(&self, random: &mut impl RandomSource, difficulty: f32, empty_hand: bool, on_fire: bool) -> Hit {
        let mut hit = Hit::default();
        if empty_hand && on_fire && random.next_float() < difficulty * IGNITE_CHANCE {
            let seconds = (IGNITE_SECONDS * difficulty as i32) as f32;
            hit.ignite_ticks = Some((seconds * TICKS_PER_SECOND).floor() as i32);
        }
        if self.breed == Breed::Husk && empty_hand {
            hit.inflicted = Some((HUNGER, HUNGER_TICKS * difficulty as i32));
        }
        if self.breed == Breed::Frostbite {
            hit.inflicted = Some((FREEZING, FROSTBITE_BITE_TICKS));
        }
        hit
    }

    pub fn drowning(&self) -> Option<Converting> {
        match self.breed {
            Breed::Zombie => Some(Converting { into: DROWNED, event: ZOMBIE_CONVERSION_EVENT }),
            Breed::Husk => Some(Converting { into: ZOMBIE, event: HUSK_CONVERSION_EVENT }),
            Breed::Frostbite => Some(Converting { into: ZOMBIE, event: FROSTBITE_TO_ZOMBIE_EVENT }),
            Breed::Drowned | Breed::Villager | Breed::Piglin => None,
        }
    }

    pub fn freezing(&self) -> Option<Converting> {
        match self.breed {
            Breed::Zombie => Some(Converting { into: FROSTBITE, event: ZOMBIE_TO_FROSTBITE_EVENT }),
            Breed::Husk => Some(Converting { into: ZOMBIE, event: HUSK_CONVERSION_EVENT }),
            Breed::Drowned => Some(Converting { into: ZOMBIE, event: DROWNED_TO_ZOMBIE_EVENT }),
            Breed::Frostbite | Breed::Villager | Breed::Piglin => None,
        }
    }

    pub fn track_drowning(&mut self, data: &mut SynchedData, eyes_in_water: bool) -> Option<Converting> {
        let drowning = self.drowning()?;
        self.drowning_tracker.tick(data, eyes_in_water).then_some(drowning)
    }

    pub fn track_freezing(&mut self, data: &mut SynchedData, freezing: bool) -> Option<Converting> {
        let conversion = self.freezing()?;
        self.freezing_tracker.tick(data, freezing).then_some(conversion)
    }

    pub fn save(&self, data: &SynchedData, (eyes_in_water, freezing): (bool, bool), put: &mut impl FnMut(&str, Tag)) {
        put(IS_BABY, Tag::Byte(i8::from(self.baby)));
        put(CAN_BREAK_DOORS, Tag::Byte(i8::from(self.can_break_doors)));
        if self.drowning().is_some() {
            self.drowning_tracker.save(data, eyes_in_water, put);
        }
        if self.freezing().is_some() {
            self.freezing_tracker.save(data, freezing, put);
        }
        if let Some(piglin) = self.piglin.as_deref() {
            piglin.save(put);
        }
    }

    pub fn saved_can_break_doors(tag: &Compound) -> bool {
        tag.boolean(CAN_BREAK_DOORS).unwrap_or(false)
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, living: &mut Living) {
        self.set_baby(data, living, tag.boolean(IS_BABY).unwrap_or(false));
        if self.drowning().is_some() {
            self.drowning_tracker.load(tag, data);
        }
        if self.freezing().is_some() {
            self.freezing_tracker.load(tag, data);
        }
        if let Some(piglin) = self.piglin.as_deref_mut() {
            piglin.load(tag);
        }
    }
}

const HARD: u8 = 3;

pub fn reinforcement_call(entity: &mut crate::game::entities::entity::Entity, source: &crate::game::play::DamageSource, place: &super::hurt::Place) -> Option<crate::game::entities::tick::Effect> {
    let mob = super::state(entity)?;
    if !matches!(mob.kind, super::MobKind::Zombie(_)) {
        return None;
    }
    let target = mob.target.or_else(|| source.causing.as_ref().filter(|culprit| culprit.living()).map(|culprit| culprit.entity_id))?;
    if place.world.difficulty != HARD {
        return None;
    }
    let chance = mob.living.attributes.value(calcite_data::attribute_ids::SPAWN_REINFORCEMENTS);
    if f64::from(entity.random.next_float()) >= chance {
        return None;
    }
    let rules = &place.world.rules;
    let spawning = rules.boolean(calcite_data::game_rule_ids::SPAWN_MOBS) && rules.boolean(calcite_data::game_rule_ids::SPAWN_MONSTERS);
    spawning.then_some(crate::game::entities::tick::Effect::Reinforce(target))
}

const CALLER_CHARGE: &str = "minecraft:reinforcement_caller_charge";
const CALLEE_CHARGE: &str = "minecraft:reinforcement_callee_charge";
const CALLER_CHARGE_STEP: f64 = -0.05;
const CALLEE_CHARGE_AMOUNT: f32 = -0.05;
const ADD_VALUE: u8 = 0;

pub fn aim_reinforcement(entity: &mut crate::game::entities::entity::Entity, target: i32) {
    zombified_piglin::aim(entity, target);
}

pub fn charge_callee(entity: &mut crate::game::entities::entity::Entity) {
    let attributes = &mut super::mob_mut(&mut entity.behavior).living.attributes;
    attributes.add_permanent_modifier(calcite_data::attribute_ids::SPAWN_REINFORCEMENTS, CALLEE_CHARGE, f64::from(CALLEE_CHARGE_AMOUNT), ADD_VALUE);
}

pub fn charge_caller(entity: &mut crate::game::entities::entity::Entity) {
    let attribute = calcite_data::attribute_ids::SPAWN_REINFORCEMENTS;
    let attributes = &mut super::mob_mut(&mut entity.behavior).living.attributes;
    let existing = attributes.modifier(attribute, CALLER_CHARGE).unwrap_or(0.0);
    attributes.remove_modifier(attribute, CALLER_CHARGE);
    attributes.add_permanent_modifier(attribute, CALLER_CHARGE, existing + CALLER_CHARGE_STEP, ADD_VALUE);
}
