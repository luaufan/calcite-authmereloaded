use calcite_data::entity_data_ids::MUSHROOM_COW_DATA_TYPE;
use calcite_data::variant_sound;
use calcite_items::{ItemStack, Stored, Value, decode_component, encode_component};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue, SimpleParticles};
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::{Animal, walk_target_on};
use super::conversion::{Conversion, Shearing, Shorn};
use super::interact::{Held, Interacted, Interactor, Swing, held_is, stack_of};
use super::offspring::Inherit;
use super::voice::{Voice, sound_id};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::effect::particle_id;
use crate::game::entities::tick::{Effect, Heard};
use crate::game::play::body::{Footstep, StepSound};
use crate::game::sounds::{NEUTRAL, PLAYERS};

pub const MOOSHROOM: &str = "minecraft:mooshroom";
const COW: &str = "minecraft:cow";
const COW_SOUNDS: &str = "minecraft:cow_sound_variant";
const CLASSIC_SOUNDS: &str = "minecraft:classic";
const MYCELIUM: &str = "minecraft:mycelium";
const BOWL: &str = "minecraft:bowl";
const SHEARS: &str = "minecraft:shears";
const MUSHROOM_STEW: &str = "minecraft:mushroom_stew";
const SUSPICIOUS_STEW: &str = "minecraft:suspicious_stew";
const STEW_COMPONENT: &str = "minecraft:suspicious_stew_effects";
const MILK_SOUND: &str = "minecraft:entity.mooshroom.milk";
const SUSPICIOUS_MILK_SOUND: &str = "minecraft:entity.mooshroom.suspicious_milk";
const EAT_SOUND: &str = "minecraft:entity.mooshroom.eat";
const EAT_VOLUME: f32 = 2.0;
const SMOKE: &str = "minecraft:smoke";
const SMOKE_COUNT: i32 = 2;
const SPELL: &str = "minecraft:effect";
const SPELL_COUNT: i32 = 4;
const SPELL_COLOR: i32 = -1;
const SPELL_POWER: f32 = 1.0;
const FEED_SPREAD: [f32; 3] = [0.5, 0.0, 0.5];
const FEED_SPEED: [f32; 3] = [0.0, 0.2, 0.0];
const BROWN: usize = 1;
const SHEAR_SOUND: &str = "minecraft:entity.mooshroom.shear";
const SHEARING_TABLE: &str = "minecraft:shearing/mooshroom";
const EXPLOSION: &str = "minecraft:explosion";
const TYPE: &str = "Type";
const STEW_EFFECTS: &str = "stew_effects";
const VARIANTS: [&str; 2] = ["red", "brown"];
const MUTATE_CHANCE: i32 = 1024;
const MILK_VOLUME: f32 = 1.0;
const MILK_PITCH: f32 = 1.0;
const CONVERT_SOUND: &str = "minecraft:entity.mooshroom.convert";
const CONVERT_VOLUME: f32 = 2.0;
const HALF: f64 = 0.5;

#[derive(Default)]
pub struct Mooshroom {
    pub animal: Animal,
    pub stew_effects: Option<Value>,
    last_bolt: Option<u128>,
}

pub fn variant(data: &SynchedData) -> usize {
    data.int(MUSHROOM_COW_DATA_TYPE).clamp(0, VARIANTS.len() as i32 - 1) as usize
}

pub fn set_variant(data: &mut SynchedData, variant: usize) {
    data.set(MUSHROOM_COW_DATA_TYPE, EntityValue::Int(variant as i32));
}

pub fn variant_name(data: &SynchedData) -> &'static str {
    VARIANTS[variant(data)]
}

pub fn walk_target_value(level: &dyn crate::game::spawning::SpawnView, block: [i32; 3]) -> f32 {
    walk_target_on(level, block, MYCELIUM)
}

pub fn voice(baby: bool, voice: Voice) -> Option<calcite_data::SoundEvent> {
    variant_sound(COW_SOUNDS, CLASSIC_SOUNDS, baby, voice.key())
}

pub fn step_sound(baby: bool) -> StepSound {
    super::variants::fixed_step(voice(baby, Voice::Step))
}

pub fn offspring(random: &mut LegacyRandom, mother: &SynchedData, father: &SynchedData) -> Inherit {
    if variant(mother) == variant(father) && random.next_int_bounded(MUTATE_CHANCE) == 0 {
        return Inherit::Mutant;
    }
    if random.next_boolean() { Inherit::Mother } else { Inherit::Father }
}

pub fn pass_on(child: &mut SynchedData, mother: &SynchedData, father: &SynchedData, inherit: Inherit) {
    let chosen = match inherit {
        Inherit::Mother | Inherit::Mixed | Inherit::Foal(_) => variant(mother),
        Inherit::Father => variant(father),
        Inherit::Mutant => 1 - variant(mother),
    };
    set_variant(child, chosen);
}

impl Mooshroom {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(TYPE, Tag::String(variant_name(data).to_owned()));
        if let Some(effects) = &self.stew_effects {
            put(STEW_EFFECTS, encode_component(stew_component(), effects));
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        let chosen = tag.string(TYPE).and_then(|name| VARIANTS.iter().position(|variant| *variant == name)).unwrap_or(0);
        set_variant(data, chosen);
        self.stew_effects = tag.get(STEW_EFFECTS).and_then(|saved| decode_component(&Stored, stew_component(), saved).result_or_partial());
    }
}

pub fn struck_by_lightning(entity: &mut Entity, bolt: u128) -> Option<Effect> {
    let crate::game::entities::entity::Behavior::Mob(mob) = &mut entity.behavior else {
        return None;
    };
    let super::MobKind::Mooshroom(mooshroom) = &mut mob.kind else {
        return None;
    };
    if mooshroom.last_bolt == Some(bolt) {
        return None;
    }
    mooshroom.last_bolt = Some(bolt);
    let flipped = 1 - variant(&entity.data);
    set_variant(&mut entity.data, flipped);
    let convert = Footstep { sound: sound_id(CONVERT_SOUND).into(), volume: CONVERT_VOLUME, pitch: MILK_PITCH, position: entity.body.position };
    (!entity.data.boolean(SILENT)).then_some(Effect::Sound(convert, NEUTRAL))
}

fn sound(name: &str, position: [f64; 3]) -> Footstep {
    Footstep { sound: sound_id(name).into(), volume: MILK_VOLUME, pitch: MILK_PITCH, position }
}

pub fn stew_component() -> u16 {
    calcite_items::component_id(STEW_COMPONENT).expect("vanilla has suspicious stew effects")
}

fn mooshroom_mut(entity: &mut Entity) -> Option<&mut Mooshroom> {
    match &mut entity.behavior {
        crate::game::entities::entity::Behavior::Mob(mob) => match &mut mob.kind {
            super::MobKind::Mooshroom(mooshroom) => Some(mooshroom),
            _ => None,
        },
        _ => None,
    }
}

fn voiced(entity: &Entity, sound: Footstep) -> Vec<Effect> {
    if entity.data.boolean(SILENT) { Vec::new() } else { vec![Effect::Sound(sound, NEUTRAL)] }
}

pub fn interact(entity: &mut Entity, baby: bool, player: &Interactor) -> Option<Interacted> {
    let position = entity.body.position;
    if held_is(player.held, BOWL) && !baby {
        let stew_effects = mooshroom_mut(entity).and_then(|mooshroom| mooshroom.stew_effects.take());
        let (result, milk) = match stew_effects {
            Some(effects) => {
                let mut stew = stack_of(SUSPICIOUS_STEW);
                stew.set_component(STEW_COMPONENT, effects);
                (stew, SUSPICIOUS_MILK_SOUND)
            }
            None => (stack_of(MUSHROOM_STEW), MILK_SOUND),
        };
        return Some(Interacted {
            swing: Some(Swing::Predicted),
            held: Held::Filled { result, limit_creative: false },
            effects: voiced(entity, sound(milk, position)),
        });
    }
    if held_is(player.held, SHEARS) && !baby {
        return Some(Interacted {
            swing: Some(Swing::Predicted),
            held: Held::Worn,
            effects: shear_effects(entity, PLAYERS, player.held).into_iter().chain([super::interact::sheared_by(entity, player)]).collect(),
        });
    }
    if variant(&entity.data) == BROWN && !baby {
        return feed(entity, player.held);
    }
    None
}

fn feed(entity: &mut Entity, held: &ItemStack) -> Option<Interacted> {
    let effects = (!held.is_empty()).then(|| calcite_data::suspicious_effects(held.item)).flatten()?;
    let [x, y, z] = entity.body.position;
    let center = [x, y + f64::from(entity.size().height) * HALF, z];
    let particles = |particle: &str, count| SimpleParticles { particle: particle_id(particle), position: center, spread: FEED_SPREAD, speed: FEED_SPEED, count };
    let mooshroom = mooshroom_mut(entity)?;
    if mooshroom.stew_effects.is_some() {
        let smoke = play::speed_particles(&particles(SMOKE, SMOKE_COUNT), &[]);
        return Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: vec![Effect::Nearby(smoke, center)] });
    }
    let entries = effects.iter().map(|effect| Value::Record(vec![Value::Reference(effect.effect), Value::Int(effect.duration)])).collect();
    mooshroom.stew_effects = Some(Value::List(entries));
    let options: Vec<u8> = SPELL_COLOR.to_be_bytes().into_iter().chain(SPELL_POWER.to_be_bytes()).collect();
    let spell = play::speed_particles(&particles(SPELL, SPELL_COUNT), &options);
    let eat = Footstep { sound: sound_id(EAT_SOUND).into(), volume: EAT_VOLUME, pitch: MILK_PITCH, position: entity.body.position };
    let effects = std::iter::once(Effect::Nearby(spell, center)).chain(voiced(entity, eat)).collect();
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects })
}

pub fn shear_effects(entity: &Entity, source: i32, tool: &ItemStack) -> Vec<Effect> {
    let position = entity.body.position;
    let height = f64::from(entity.size().height);
    let heard = Heard { sound: sound(SHEAR_SOUND, position), source, entity: true, except: None };
    let shearing = Shearing {
        table: SHEARING_TABLE,
        tool: tool.clone(),
        shorn: Shorn::Atop(height),
    };
    let conversion = Conversion {
        kind: COW,
        keep: false,
        after: vec![Effect::ParticleAbove(EXPLOSION, height * HALF), Effect::Shear(Box::new(shearing))],
        grown_from: None,
        finalized: false,
    };
    vec![Effect::Heard(heard), Effect::Convert(Box::new(conversion))]
}
