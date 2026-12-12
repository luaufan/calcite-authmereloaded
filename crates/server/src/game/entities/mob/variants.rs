use std::cell::RefCell;

use calcite_data::{SoundEvent, variant_sound};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::spawn::{SpawnContext, select_variant};
use super::voice::Voice;
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use crate::world::{registry_entries, registry_id};

const VARIANT: &str = "variant";
const SOUND_VARIANT: &str = "sound_variant";
pub const STEP_VOLUME: f32 = 0.15;
pub const STEP_PITCH: f32 = 1.0;

thread_local! {
    static VOICES: RefCell<Vec<(VoiceKey, Option<SoundEvent>)>> = const { RefCell::new(Vec::new()) };
}

type VoiceKey = (usize, i32, bool, u8);

pub struct Variants {
    pub variant: u8,
    pub variant_registry: &'static str,
    pub sound: u8,
    pub sound_registry: &'static str,
}

pub(super) fn key_in(data: &SynchedData, slot: u8, registry: &str) -> Option<&'static str> {
    let EntityValue::Id(_, id) = data.get(slot) else {
        return None;
    };
    registry_entries(registry)?.get(*id as usize).copied()
}

pub(super) fn set_key_in(data: &mut SynchedData, slot: u8, registry: &str, key: &str) {
    let Some(id) = registry_id(registry, key) else {
        return;
    };
    if let EntityValue::Id(serializer, _) = *data.get(slot) {
        data.set(slot, EntityValue::Id(serializer, id));
    }
}

pub fn pick_random(registry: &str, random: &mut impl RandomSource) -> Option<&'static str> {
    let entries = registry_entries(registry)?;
    if entries.is_empty() {
        return None;
    }
    Some(entries[random.next_int_bounded(entries.len() as i32) as usize])
}

impl Variants {
    pub fn variant(&self, data: &SynchedData) -> Option<&'static str> {
        key_in(data, self.variant, self.variant_registry)
    }

    pub fn sound_variant(&self, data: &SynchedData) -> Option<&'static str> {
        key_in(data, self.sound, self.sound_registry)
    }

    pub fn voice(&self, data: &SynchedData, baby: bool, voice: Voice) -> Option<SoundEvent> {
        let EntityValue::Id(_, id) = *data.get(self.sound) else {
            return None;
        };
        let key = (self.sound_registry.as_ptr() as usize, id, baby, voice as u8);
        if let Some(found) = VOICES.with_borrow(|voices| voices.iter().find(|(seen, _)| *seen == key).map(|&(_, found)| found)) {
            return found;
        }
        let found = self.sound_variant(data).and_then(|variant| variant_sound(self.sound_registry, variant, baby, voice.key()));
        VOICES.with_borrow_mut(|voices| voices.push((key, found)));
        found
    }

    pub fn step_sound(&self, data: &SynchedData, baby: bool) -> StepSound {
        fixed_step(self.voice(data, baby, Voice::Step))
    }

    pub fn finalize_spawn(&self, data: &mut SynchedData, context: &SpawnContext, random: &mut impl RandomSource) {
        if let Some(variant) = select_variant(self.variant_registry, context, random) {
            set_key_in(data, self.variant, self.variant_registry, variant);
        }
        if let Some(sound) = pick_random(self.sound_registry, random) {
            set_key_in(data, self.sound, self.sound_registry, sound);
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(variant) = self.variant(data) {
            put(VARIANT, Tag::String(variant.to_owned()));
        }
        if let Some(sound) = self.sound_variant(data) {
            put(SOUND_VARIANT, Tag::String(sound.to_owned()));
        }
    }

    pub fn set_variant(&self, data: &mut SynchedData, key: &str) {
        set_key_in(data, self.variant, self.variant_registry, key);
    }

    pub fn set_sound(&self, data: &mut SynchedData, key: &str) {
        set_key_in(data, self.sound, self.sound_registry, key);
    }

    pub fn set_variant_id(&self, data: &mut SynchedData, id: u32) {
        if let EntityValue::Id(serializer, _) = *data.get(self.variant) {
            data.set(self.variant, EntityValue::Id(serializer, id as i32));
        }
    }

    pub fn set_sound_id(&self, data: &mut SynchedData, id: u32) {
        if let EntityValue::Id(serializer, _) = *data.get(self.sound) {
            data.set(self.sound, EntityValue::Id(serializer, id as i32));
        }
    }

    pub fn load(&self, tag: &Compound, data: &mut SynchedData) {
        if let Some(variant) = tag.string(VARIANT) {
            set_key_in(data, self.variant, self.variant_registry, variant);
        }
        if let Some(sound) = tag.string(SOUND_VARIANT) {
            set_key_in(data, self.sound, self.sound_registry, sound);
        }
    }
}

pub fn fixed_step(sound: Option<SoundEvent>) -> StepSound {
    sound.map_or(StepSound::Silent, |sound| StepSound::Fixed { sound, volume: STEP_VOLUME, pitch: STEP_PITCH })
}
