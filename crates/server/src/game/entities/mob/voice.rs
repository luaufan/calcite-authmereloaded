use calcite_data::damage_tags::NO_HURT_SOUND;
use calcite_data::{SoundEvent, registry};
use calcite_random::{LegacyRandom, RandomSource};

use super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::{Footstep, StepSound};

const SOUND_EVENTS: &str = "minecraft:sound_event";
const PITCH_SPREAD: f32 = 0.2;
const ADULT_PITCH: f32 = 1.0;
const BABY_PITCH: f32 = 1.5;
const ZOMBIE_VILLAGER_BABY_PITCH: f32 = 2.0;
const VOLUME: f32 = 1.0;
const NEUTRAL: i32 = 6;
const GENERIC_SWIM: &str = "minecraft:entity.generic.swim";
pub const GENERIC_SPLASH: &str = "minecraft:entity.generic.splash";
const HOSTILE_SWIM: &str = "minecraft:entity.hostile.swim";
const HOSTILE_SPLASH: &str = "minecraft:entity.hostile.splash";
const TURTLE_SWIM: &str = "minecraft:entity.turtle.swim";

#[derive(Clone, Copy)]
pub enum Voice {
    Ambient,
    Hurt,
    Death,
    Eat,
    Step,
}

impl Voice {
    pub fn key(self) -> &'static str {
        match self {
            Voice::Ambient => "ambient_sound",
            Voice::Hurt => "hurt_sound",
            Voice::Death => "death_sound",
            Voice::Eat => "eat_sound",
            Voice::Step => "step_sound",
        }
    }
}

pub fn sound_id(name: &str) -> u32 {
    registry(SOUND_EVENTS)
        .and_then(|events| events.id_of(name))
        .unwrap_or_else(|| panic!("{name} is a vanilla sound event")) as u32
}

impl MobState {
    pub fn baby(&self) -> bool {
        match &self.kind {
            MobKind::Zombie(zombie) => zombie.baby,
            MobKind::Nether(nether) if let Some(baby) = nether.baby() => baby,
            MobKind::ArmorStand(stand) => stand.small(),
            kind => kind.ageable().is_some_and(|ageable| ageable.age < 0 && !ageable.never_baby),
        }
    }

    pub fn sound_source(&self) -> i32 {
        match &self.kind {
            MobKind::Rabbit(rabbit) if rabbit.hops.evil => super::monster::HOSTILE,
            MobKind::Golem(super::golem::Golem::Shulker(_)) => super::monster::HOSTILE,
            MobKind::Hostile(hostile) if hostile.neutral_sounds() => NEUTRAL,
            MobKind::Pig(_)
            | MobKind::Cow(_)
            | MobKind::Mooshroom(_)
            | MobKind::Sheep(_)
            | MobKind::Chicken(_)
            | MobKind::Rabbit(_)
            | MobKind::Armadillo(_)
            | MobKind::Goat(_) | MobKind::Sniffer(_) | MobKind::Allay(_)
            | MobKind::Frog(_)
            | MobKind::Axolotl(_) | MobKind::Nautilus(_)
            | MobKind::Fauna(_)
            | MobKind::Equine(_)
            | MobKind::Aquatic(_)
            | MobKind::Villager(_)
            | MobKind::Trader(_)
            | MobKind::Bat(_)
            | MobKind::Golem(_)
            | MobKind::HappyGhast(_)
            | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => NEUTRAL,
            MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) => super::monster::HOSTILE,
            MobKind::Nether(nether) => nether.sound_source(),
        }
    }

    pub fn sound_volume(&self) -> f32 {
        match self.kind {
            MobKind::Hostile(super::hostile::Hostile::Warden(_)) => super::hostile::WARDEN_SOUND_VOLUME,
            MobKind::Pig(_)
            | MobKind::Sheep(_)
            | MobKind::Chicken(_)
            | MobKind::Rabbit(_)
            | MobKind::Armadillo(_)
            | MobKind::Goat(_) | MobKind::Sniffer(_)
            | MobKind::Frog(_)
            | MobKind::Axolotl(_) | MobKind::Nautilus(_)
            | MobKind::Zombie(_) | MobKind::Raider(_) | MobKind::Guardian(_)
            | MobKind::Villager(_)
            | MobKind::Trader(_)
            | MobKind::Golem(_)
            | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => VOLUME,
            MobKind::Nether(ref nether) => nether.sound_volume().unwrap_or(VOLUME),
            MobKind::Hostile(ref hostile) => hostile.sound_volume().unwrap_or(VOLUME),
            MobKind::Cow(_) | MobKind::Mooshroom(_) => super::cow::SOUND_VOLUME,
            MobKind::Allay(_) => super::allay::SOUND_VOLUME,
            MobKind::Aquatic(ref aquatic) => aquatic.sound_volume(),
            MobKind::Fauna(ref fauna) => fauna.sound_volume(),
            MobKind::Equine(_) => super::equine::SOUND_VOLUME,
            MobKind::Bat(_) => super::bat::SOUND_VOLUME,
            MobKind::HappyGhast(_) => super::happy_ghast::sound_volume(self.baby()),
        }
    }

    pub fn voice(&self, data: &SynchedData, voice: Voice, in_water: bool) -> Option<SoundEvent> {
        match &self.kind {
            MobKind::Guardian(guardian) => guardian.voice(voice, in_water).map(SoundEvent::from),
            MobKind::Bat(_) => super::bat::voice(voice).map(SoundEvent::from),
            MobKind::Golem(golem) => golem.voice(data, voice).map(SoundEvent::from),
            MobKind::Nether(nether) => super::nether::voice(self, nether, voice).map(SoundEvent::from),
            MobKind::Raider(raider) => raider.voice(voice).map(SoundEvent::from),
            MobKind::Mooshroom(_) => super::mooshroom::voice(self.baby(), voice),
            MobKind::Sheep(_) => super::sheep::voice(voice).map(SoundEvent::from),
            MobKind::Rabbit(_) => super::rabbit::voice(voice).map(SoundEvent::from),
            MobKind::Armadillo(armadillo) => super::armadillo::voice(&armadillo.shell, voice).map(SoundEvent::from),
            MobKind::Goat(_) => super::goat::voice(data, voice).map(SoundEvent::from),
            MobKind::Frog(_) => super::frog::voice(voice).map(SoundEvent::from),
            MobKind::Axolotl(_) => super::axolotl::voice(voice).map(SoundEvent::from),
            MobKind::Nautilus(nautilus) => nautilus.voice(self.baby(), voice, in_water).map(SoundEvent::from),
            MobKind::Sniffer(_) => super::sniffer::voice(data, voice).map(SoundEvent::from),
            MobKind::HappyGhast(_) => super::happy_ghast::voice(self.baby(), voice).map(SoundEvent::from),
            MobKind::Allay(_) => super::allay::voice(super::allay::holding(self).is_some(), voice).map(SoundEvent::from),
            MobKind::Aquatic(aquatic) => aquatic.voice(voice, false).map(SoundEvent::from),
            MobKind::Villager(villager) => super::villager::voice(villager, data, voice).map(SoundEvent::from),
            MobKind::Trader(trader) => super::wandering_trader::voice(trader, voice).map(SoundEvent::from),
            MobKind::Zombie(zombie) => zombie.voice(voice, in_water).map(SoundEvent::from),
            MobKind::Hostile(super::hostile::Hostile::Warden(warden)) => {
                let target = self.thinker.as_deref().and_then(|thinker| super::hostile::warden_attack_target(&thinker.mind.memories));
                warden.voice(data, voice, target).map(SoundEvent::from)
            }
            MobKind::Hostile(hostile) => hostile.voice(data, voice).map(SoundEvent::from),
            MobKind::ArmorStand(_) => super::armor_stand::voice(voice).map(SoundEvent::from),
            MobKind::Mannequin(_) => super::mannequin::voice(voice).map(SoundEvent::from),
            MobKind::Fauna(fauna) => fauna.voice(data, self.baby(), voice),
            MobKind::Equine(equine) => equine.breed.voice(self.baby(), voice, false).map(SoundEvent::from),
            _ => self.kind.variants()?.voice(data, self.baby(), voice),
        }
    }

    pub fn step_sound(&self, data: &SynchedData) -> StepSound {
        match &self.kind {
            MobKind::Pig(_) | MobKind::Cow(_) | MobKind::Chicken(_) => {
                self.kind.variants().expect("variant families have variants").step_sound(data, self.baby())
            }
            MobKind::Mooshroom(_) => super::mooshroom::step_sound(self.baby()),
            MobKind::Sheep(_) => super::sheep::step_sound(),
            MobKind::Hostile(hostile) => hostile.step_sound(),
            MobKind::Armadillo(_) => super::armadillo::step_sound(),
            MobKind::Goat(_) => super::goat::step_sound(),
            MobKind::Frog(_) => super::frog::step_sound(),
            MobKind::Sniffer(_) => super::sniffer::step_sound(),
            MobKind::Allay(_) | MobKind::Nautilus(_) => StepSound::Silent,
            MobKind::Fauna(fauna) => fauna.step_sound(data, self.baby()),
            MobKind::Equine(_) => StepSound::Deferred,
            MobKind::Aquatic(aquatic) => aquatic.step_sound(),
            MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::HappyGhast(_) => StepSound::Silent,
            MobKind::Golem(golem) => golem.step_sound(data),
            MobKind::Raider(raider) => raider.step_sound(),
            MobKind::Rabbit(_) | MobKind::Axolotl(_) | MobKind::Villager(_) | MobKind::Trader(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => StepSound::Block,
            MobKind::Zombie(zombie) => zombie.step_sound(),
            MobKind::Nether(nether) => super::nether::step_sound(nether, false),
        }
    }

    pub fn swim_sound(&self) -> u32 {
        match &self.kind {
            MobKind::Aquatic(aquatic) => aquatic.swim_sound(),
            MobKind::Axolotl(_) => sound_id(super::axolotl::SWIM_SOUND),
            MobKind::Nautilus(nautilus) => nautilus.swim_sound(self.baby()),
            MobKind::Fauna(super::fauna::Fauna::Turtle(_)) => sound_id(TURTLE_SWIM),
            MobKind::Zombie(zombie) if zombie.drowned() => sound_id(super::drowned::SWIM_SOUND),
            kind if kind.hostile_swimmer() => sound_id(HOSTILE_SWIM),
            _ => sound_id(GENERIC_SWIM),
        }
    }

    pub fn splash_sound(&self) -> u32 {
        match &self.kind {
            MobKind::Aquatic(aquatic) => aquatic.splash_sound(),
            MobKind::Axolotl(_) => sound_id(super::axolotl::SPLASH_SOUND),
            kind if kind.hostile_swimmer() => sound_id(HOSTILE_SPLASH),
            _ => sound_id(GENERIC_SPLASH),
        }
    }

    pub fn make_sound(&self, data: &SynchedData, random: &mut LegacyRandom, (position, in_water): ([f64; 3], bool), voice: Voice) -> Option<Effect> {
        let sound = self.voice(data, voice, in_water)?;
        self.speak(data, random, position, sound, &self.voicing())
    }

    fn speak(&self, data: &SynchedData, random: &mut LegacyRandom, position: [f64; 3], sound: SoundEvent, voicing: &Voicing) -> Option<Effect> {
        if !matches!(self.kind, MobKind::HappyGhast(_)) {
            return sound_effect(data, random, position, sound, voicing);
        }
        let step = Footstep { sound, volume: voicing.volume, pitch: super::happy_ghast::VOICE_PITCH, position };
        (!data.boolean(SILENT)).then_some(Effect::Sound(step, voicing.source))
    }

    pub fn make_ambient_sound(&self, data: &SynchedData, random: &mut LegacyRandom, position: [f64; 3], moment: &super::fauna::Ambience) -> Option<Effect> {
        if let MobKind::Nether(nether) = &self.kind
            && let Some(sound) = super::nether::ambient_voice(nether, self.thinker.as_deref(), data, moment.zombifies)
        {
            return sound_effect(data, random, position, sound?, &self.voicing());
        }
        let mut volume = None;
        let sound = match &self.kind {
            MobKind::Fauna(fauna) => {
                let (sound, loud) = fauna.ambient_voice(data, random, self.baby(), moment)?;
                volume = loud;
                sound
            }
            MobKind::Aquatic(aquatic) => aquatic.voice(Voice::Ambient, moment.in_water)?.into(),
            MobKind::Axolotl(_) => super::axolotl::ambient_voice(data, moment.in_water)?.into(),
            MobKind::Nautilus(nautilus) => nautilus.voice(self.baby(), Voice::Ambient, moment.under_water)?.into(),
            MobKind::Equine(equine) => equine.breed.voice(self.baby(), Voice::Ambient, moment.eye_in_water)?.into(),
            MobKind::Bat(_) => super::bat::ambient_voice(data, random)?.into(),
            MobKind::Zombie(super::zombie::Zombie { piglin: Some(piglin), .. }) => piglin.ambient_voice(moment.game_time).into(),
            _ => self.voice(data, Voice::Ambient, moment.in_water)?,
        };
        let mut voicing = self.voicing();
        voicing.volume = volume.unwrap_or(voicing.volume);
        self.speak(data, random, position, sound, &voicing)
    }

    pub fn make_hurt_sound(&self, data: &SynchedData, random: &mut LegacyRandom, (position, in_water): ([f64; 3], bool), source: &DamageSource) -> Option<Effect> {
        if source.is(NO_HURT_SOUND) {
            return None;
        }
        let sound = if super::fauna::armor_absorbs(self, source) { super::fauna::armor_damage_sound().into() } else { self.voice(data, Voice::Hurt, in_water)? };
        self.speak(data, random, position, sound, &self.voicing())
    }

    pub fn voicing(&self) -> Voicing {
        let pitch_scale = if matches!(self.kind, MobKind::Bat(_)) { super::bat::PITCH_SCALE } else { 1.0 };
        let pitch = match &self.kind {
            MobKind::Zombie(zombie) if zombie.villager.is_some() && self.baby() => ZOMBIE_VILLAGER_BABY_PITCH,
            _ => base_pitch(self.baby()),
        };
        Voicing { volume: self.sound_volume(), baby: self.baby(), pitch, source: self.sound_source(), pitch_scale }
    }
}

pub fn base_pitch(baby: bool) -> f32 {
    if baby { BABY_PITCH } else { ADULT_PITCH }
}

pub struct Voicing {
    pub volume: f32,
    pub baby: bool,
    pub pitch: f32,
    pub source: i32,
    pub pitch_scale: f32,
}

pub fn sound_effect(data: &SynchedData, random: &mut LegacyRandom, position: [f64; 3], sound: impl Into<SoundEvent>, voicing: &Voicing) -> Option<Effect> {
    let pitch = ((random.next_float() - random.next_float()) * PITCH_SPREAD + voicing.pitch) * voicing.pitch_scale;
    let step = Footstep { sound: sound.into(), volume: voicing.volume, pitch, position };
    (!data.boolean(SILENT)).then_some(Effect::Sound(step, voicing.source))
}
