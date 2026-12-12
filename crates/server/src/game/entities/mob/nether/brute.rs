use calcite_ai::brain::GlobalPos;
use calcite_ai::brain::keys::HOME;
use calcite_data::entity_data_ids::ABSTRACT_PIGLIN_DATA_IMMUNE_TO_ZOMBIFICATION;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::interact::{held_is, stack_of};
use super::super::spawn::finalize_mob;
use super::super::voice::{Voice, sound_id};
use super::super::mob_mut;
use super::Nether;
use super::piglin::immune_to_zombification;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::play::body::StepSound;

pub const PIGLIN_BRUTE: &str = "minecraft:piglin_brute";
pub const CLASS_NAME: &str = "PiglinBrute";
pub const EXPERIENCE: i32 = 20;
pub const AMBIENT: &str = "minecraft:entity.piglin_brute.ambient";
pub const ANGRY: &str = "minecraft:entity.piglin_brute.angry";
pub const CONVERTED: &str = "minecraft:entity.piglin_brute.converted_to_zombified";
const GOLDEN_AXE: &str = "minecraft:golden_axe";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;

#[derive(Default)]
pub struct Brute {
    pub time_in_overworld: i32,
}

impl Brute {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("IsImmuneToZombification", Tag::Byte(i8::from(immune_to_zombification(data))));
        put("TimeInOverworld", Tag::Int(self.time_in_overworld));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        data.set(ABSTRACT_PIGLIN_DATA_IMMUNE_TO_ZOMBIFICATION, EntityValue::Bool(tag.boolean("IsImmuneToZombification").unwrap_or(false)));
        self.time_in_overworld = tag.int("TimeInOverworld").unwrap_or(0);
    }
}

pub fn is_brute(entity: &Entity) -> bool {
    matches!(super::nether(entity), Some(Nether::Brute(_)))
}

pub fn wants_to_pick_up(stack: &ItemStack) -> bool {
    held_is(stack, GOLDEN_AXE)
}

fn remember_home(entity: &mut Entity, dimension: &str) {
    let pos = entity.body.position.map(|axis| axis.floor() as i32);
    if let Some(thinker) = mob_mut(&mut entity.behavior).thinker.as_deref_mut() {
        thinker.mind.memories.set(HOME, GlobalPos { dimension: dimension.to_owned(), pos });
    }
}

pub fn finalize(entity: &mut Entity, dimension: &str, random: &mut impl RandomSource) {
    remember_home(entity, dimension);
    mob_mut(&mut entity.behavior).equipment.set(EquipmentSlot::MainHand, Some(stack_of(GOLDEN_AXE)));
    finalize_mob(entity, random);
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Hurt => "minecraft:entity.piglin_brute.hurt",
        Voice::Death => "minecraft:entity.piglin_brute.death",
        Voice::Ambient | Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id("minecraft:entity.piglin_brute.step").into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}
