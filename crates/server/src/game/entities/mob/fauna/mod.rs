mod anger;
mod bear_view;
mod bee;
mod birth;
mod care;
mod cat;
mod components;
mod feline;
mod feline_care;
mod fox;
mod fox_life;
mod fox_view;
mod hooks;
mod keeper;
mod life;
mod ocelot;
mod panda;
mod panda_care;
mod panda_life;
mod panda_view;
mod parrot;
mod parrot_care;
mod perch_view;
mod pet;
mod polar_bear;
mod shake;
mod temper;
mod turtle;
mod turtle_view;
mod view;
mod wolf;

use calcite_data::SoundEvent;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::ageable::Animal;
use super::living::Living;
use super::variants::Variants;
use super::voice::Voice;
use super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;
pub use care::interact;
pub use components::{apply_stack_components, implicit_components};
pub use care::{feed as feed_pet, owned_by as owned_by_player};
pub use hooks::{ai_step, refuses_leash, tame_wolf_owner, parrot_ai_step_start, parrot_call, bee_after_think, bee_custom_server_ai_step, bee_mind, constructed_with_random, flapping, flaps, is_bee, is_parrot, keeps_love_while_aging, tick_end};
pub use keeper::{Keeper, Perch, Sight, owner_of};
pub use birth::{breed_sound, finalize, pass_on};
pub use life::{actually_hurt, armor_absorbs, died, hurt_server};
pub use temper::{AngerHost, Temperament, anger_unsettled, forget_and_refresh, forgive_dead_player, settle_loaded_anger, update_anger, update_persistent_anger};
pub use view::{AngerCtx, PetCtx, alert_allowed, angry_at, may_mate, owned_by};
pub use cat::{is_cat, sitting_cat};
pub use pet::{Pet, adopt, is_tame, owner as pet_owner, set_owner as set_pet_owner, set_tame_flag, taming_event};
pub use polar_bear::WATER_SLOW_DOWN as POLAR_BEAR_WATER_SLOW_DOWN;
pub use anger::{Anger, is_angry};
pub use panda::PandaMind;
pub use panda_life::{
    after_think as panda_after_think, attack_sound as panda_attack_sound, hurt_server as panda_hurt_server, inherit_genes as inherit_panda_genes, 
    pick_up as panda_pick_up, spend_gene_pick as spend_panda_gene_pick, tick_end as panda_tick_end,
};
pub use bee::{attracts_bees, BeeEntering, Leaving, StingBackup, leave_hive, provoke_released, sting_missed, stung, tentative_sting, without_ignored_tags, walk_target_value as bee_walk_target_value};
pub use wolf::{Wolf, armor_damage_sound};
pub use parrot::wing_beat as parrot_wing_beat;
pub use feline::{Feline, MORNING_GIFT_TABLE, hiss, stepping_carefully};

pub use fox_life::{
    ai_step_start as fox_ai_step_start, can_hold as fox_can_hold, clear_states as calm_fox, drop_mouth_item, eating_sound as fox_eating_sound,
    inherit_variant as inherit_fox_variant, is_asleep as fox_asleep, is_crouching as fox_crouching, is_fox, pick_up as fox_pick_up, tick_end as fox_tick_end, trust as trust_fox,
};
pub use parrot::{IMITATION_VOLUME as PARROT_IMITATION_VOLUME, PARROT, ambient_sound as parrot_ambient_sound, imitate_nearby_mobs, pitch as parrot_pitch, shoulder_variant};
pub use turtle::{GROW_TABLE as TURTLE_GROW_TABLE, Turtle, TurtleState, spawn_walk_target_value as turtle_walk_target_value, walk_target_value as turtle_walk_target};
pub use turtle_view::{LaidEgg, is_turtle, lay_egg_events, set_turtle_steering, turtle_travel};

const FULL_VOLUME: f32 = 1.0;

pub struct FaunaParts<'a> {
    pub animal: &'a mut Animal,
    pub pet: Option<&'a mut Pet>,
    pub anger: Option<&'a mut anger::Anger>,
    pub turtle: Option<&'a mut turtle::TurtleState>,
    pub bee: Option<&'a mut calcite_ai::BeeMind>,
    pub feline: Option<&'a mut Feline>,
    pub fox_crouch: Option<&'a mut f32>,
    pub bear_warning: Option<&'a mut i32>,
    pub panda: Option<&'a mut panda::PandaMind>,
}

pub struct Ambience {
    pub game_time: i64,
    pub in_water: bool,
    pub eye_in_water: bool,
    pub under_water: bool,
    pub on_ground: bool,
    pub call: Option<u32>,
    pub dark: bool,
    pub alone: bool,
    pub zombifies: bool,
}

pub enum Fauna {
    Wolf(Wolf),
    Bee(bee::Bee),
    Turtle(Box<Turtle>),
    Cat(cat::Cat),
    Ocelot(ocelot::Ocelot),
    Parrot(parrot::Parrot),
    Fox(fox::Fox),
    PolarBear(polar_bear::PolarBear),
    Panda(panda::Panda),
}

impl Fauna {
    pub fn create(name: &str) -> Option<Fauna> {
        match name {
            wolf::WOLF => Some(Fauna::Wolf(Wolf::default())),
            bee::BEE => Some(Fauna::Bee(bee::Bee::default())),
            turtle::TURTLE => Some(Fauna::Turtle(Box::default())),
            cat::CAT => Some(Fauna::Cat(cat::Cat::default())),
            ocelot::OCELOT => Some(Fauna::Ocelot(ocelot::Ocelot::default())),
            parrot::PARROT => Some(Fauna::Parrot(parrot::Parrot::new())),
            fox::FOX => Some(Fauna::Fox(fox::Fox::default())),
            polar_bear::POLAR_BEAR => Some(Fauna::PolarBear(polar_bear::PolarBear::default())),
            panda::PANDA => Some(Fauna::Panda(panda::Panda::default())),
            _ => None,
        }
    }

    pub fn constructed(&mut self, data: &mut SynchedData) {
        match self {
            Fauna::Wolf(_) => pet::set_tame_flag(data, false),
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => {}
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Fauna::Wolf(_) => wolf::CLASS_NAME,
            Fauna::Bee(_) => bee::CLASS_NAME,
            Fauna::Turtle(_) => turtle::CLASS_NAME,
            Fauna::Cat(_) => cat::CLASS_NAME,
            Fauna::Ocelot(_) => ocelot::CLASS_NAME,
            Fauna::Parrot(_) => parrot::CLASS_NAME,
            Fauna::Fox(_) => fox::CLASS_NAME,
            Fauna::PolarBear(_) => polar_bear::CLASS_NAME,
            Fauna::Panda(_) => panda::CLASS_NAME,
        }
    }

    pub fn animal(&self) -> &Animal {
        match self {
            Fauna::Wolf(wolf) => &wolf.animal,
            Fauna::Bee(bee) => &bee.animal,
            Fauna::Turtle(turtle) => &turtle.animal,
            Fauna::Cat(cat) => &cat.animal,
            Fauna::Ocelot(ocelot) => &ocelot.animal,
            Fauna::Parrot(parrot) => &parrot.animal,
            Fauna::Fox(fox) => &fox.animal,
            Fauna::PolarBear(bear) => &bear.animal,
            Fauna::Panda(panda) => &panda.animal,
        }
    }

    pub fn animal_mut(&mut self) -> &mut Animal {
        match self {
            Fauna::Wolf(wolf) => &mut wolf.animal,
            Fauna::Bee(bee) => &mut bee.animal,
            Fauna::Turtle(turtle) => &mut turtle.animal,
            Fauna::Cat(cat) => &mut cat.animal,
            Fauna::Ocelot(ocelot) => &mut ocelot.animal,
            Fauna::Parrot(parrot) => &mut parrot.animal,
            Fauna::Fox(fox) => &mut fox.animal,
            Fauna::PolarBear(bear) => &mut bear.animal,
            Fauna::Panda(panda) => &mut panda.animal,
        }
    }

    pub fn split(&mut self) -> FaunaParts<'_> {
        match self {
            Fauna::Wolf(wolf) => FaunaParts { animal: &mut wolf.animal, pet: Some(&mut wolf.pet), anger: Some(&mut wolf.anger), turtle: None, bee: None, feline: None, fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Bee(bee) => FaunaParts { animal: &mut bee.animal, pet: None, anger: Some(&mut bee.anger), turtle: None, bee: Some(&mut bee.mind), feline: None, fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Turtle(turtle) => FaunaParts { animal: &mut turtle.animal, pet: None, anger: None, turtle: Some(&mut turtle.state), bee: None, feline: None, fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Cat(cat) => FaunaParts { animal: &mut cat.animal, pet: Some(&mut cat.pet), anger: None, turtle: None, bee: None, feline: Some(&mut cat.feline), fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Ocelot(ocelot) => FaunaParts { animal: &mut ocelot.animal, pet: None, anger: None, turtle: None, bee: None, feline: Some(&mut ocelot.feline), fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Parrot(parrot) => FaunaParts { animal: &mut parrot.animal, pet: Some(&mut parrot.pet), anger: None, turtle: None, bee: None, feline: None, fox_crouch: None, bear_warning: None, panda: None },
            Fauna::Fox(fox) => FaunaParts { animal: &mut fox.animal, pet: None, anger: None, turtle: None, bee: None, feline: None, fox_crouch: Some(&mut fox.crouch_amount), bear_warning: None, panda: None },
            Fauna::PolarBear(bear) => FaunaParts { animal: &mut bear.animal, pet: None, anger: Some(&mut bear.anger), turtle: None, bee: None, feline: None, fox_crouch: None, bear_warning: Some(&mut bear.warning_ticks), panda: None },
            Fauna::Panda(panda) => FaunaParts { animal: &mut panda.animal, pet: None, anger: None, turtle: None, bee: None, feline: None, fox_crouch: None, bear_warning: None, panda: Some(&mut panda.mind) },
        }
    }

    pub fn panic_causes(&self, baby: bool) -> calcite_data::DamageTag {
        match self {
            Fauna::Wolf(_) => calcite_data::damage_tags::PANIC_ENVIRONMENTAL_CAUSES,
            Fauna::PolarBear(_) if !baby => calcite_data::damage_tags::PANIC_ENVIRONMENTAL_CAUSES,
            Fauna::Panda(_) => calcite_data::damage_tags::PANIC_ENVIRONMENTAL_CAUSES,
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) => calcite_data::damage_tags::PANIC_CAUSES,
        }
    }

    pub fn anger_slot(&self) -> Option<u8> {
        match self {
            Fauna::Wolf(_) => Some(wolf::ANGER_SLOT),
            Fauna::Bee(_) => Some(bee::ANGER_SLOT),
            Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => None,
        }
    }

    pub fn pet(&self) -> Option<&Pet> {
        match self {
            Fauna::Wolf(wolf) => Some(&wolf.pet),
            Fauna::Cat(cat) => Some(&cat.pet),
            Fauna::Parrot(parrot) => Some(&parrot.pet),
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Ocelot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => None,
        }
    }

    pub fn variants(&self) -> Option<&'static Variants> {
        match self {
            Fauna::Wolf(_) => Some(&wolf::VARIANTS),
            Fauna::Cat(_) => Some(&cat::VARIANTS),
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => None,
        }
    }

    pub fn baby_dimensions(&self) -> Dimensions {
        match self {
            Fauna::Wolf(_) => wolf::BABY_DIMENSIONS,
            Fauna::Bee(_) => bee::BABY_DIMENSIONS,
            Fauna::Turtle(_) => turtle::BABY_DIMENSIONS,
            Fauna::Cat(_) => cat::BABY_DIMENSIONS,
            Fauna::Ocelot(_) => ocelot::BABY_DIMENSIONS,
            Fauna::Parrot(_) => parrot::DIMENSIONS,
            Fauna::Fox(_) => fox::BABY_DIMENSIONS,
            Fauna::PolarBear(_) => polar_bear::BABY_DIMENSIONS,
            Fauna::Panda(_) => panda::BABY_DIMENSIONS,
        }
    }

    pub fn sound_volume(&self) -> f32 {
        match self {
            Fauna::Wolf(_) => wolf::SOUND_VOLUME,
            Fauna::Bee(_) => bee::SOUND_VOLUME,
            Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => FULL_VOLUME,
        }
    }

    pub fn voice(&self, data: &SynchedData, baby: bool, voice: Voice) -> Option<SoundEvent> {
        match self {
            Fauna::Wolf(_) => wolf::voice(data, baby, voice),
            Fauna::Cat(_) => cat::voice(data, baby, voice),
            Fauna::Bee(_) => bee::voice(voice).map(SoundEvent::from),
            Fauna::Turtle(_) => turtle::voice(baby, voice).map(SoundEvent::from),
            Fauna::Ocelot(_) => ocelot::voice(voice).map(SoundEvent::from),
            Fauna::Parrot(_) => parrot::voice(voice).map(SoundEvent::from),
            Fauna::Fox(_) => fox::voice(voice).map(SoundEvent::from),
            Fauna::PolarBear(_) => polar_bear::voice(baby, voice).map(SoundEvent::from),
            Fauna::Panda(_) => panda::voice(data, voice).map(SoundEvent::from),
        }
    }

    pub fn ambient_voice(&self, data: &SynchedData, random: &mut impl RandomSource, baby: bool, moment: &Ambience) -> Option<(SoundEvent, Option<f32>)> {
        if let Fauna::Fox(_) = self {
            let (sound, loud) = fox::ambient_voice(data, random, moment.dark, moment.alone);
            return Some((sound.into(), loud));
        }
        let sound = match self {
            Fauna::Wolf(_) => wolf::ambient_voice(data, random, baby, moment.game_time),
            Fauna::Cat(cat) => cat::ambient_voice(data, random, baby, cat.animal.in_love > 0),
            Fauna::Bee(_) | Fauna::Fox(_) => None,
            Fauna::Turtle(_) => turtle::ambient_voice(baby, moment.in_water, moment.on_ground).map(SoundEvent::from),
            Fauna::Ocelot(_) => ocelot::voice(Voice::Ambient).map(SoundEvent::from),
            Fauna::Parrot(_) => moment.call.map(SoundEvent::from),
            Fauna::PolarBear(_) => polar_bear::voice(baby, Voice::Ambient).map(SoundEvent::from),
            Fauna::Panda(_) => panda::voice(data, Voice::Ambient).map(SoundEvent::from),
        };
        sound.map(|sound| (sound, None))
    }

    pub fn step_sound(&self, data: &SynchedData, baby: bool) -> StepSound {
        match self {
            Fauna::Wolf(_) => wolf::VARIANTS.step_sound(data, baby),
            Fauna::Bee(_) => StepSound::Silent,
            Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Fox(_) => StepSound::Block,
            Fauna::Parrot(_) => parrot::voice(Voice::Step).map_or(StepSound::Block, |sound| StepSound::Fixed { sound: sound.into(), volume: parrot::STEP_VOLUME, pitch: 1.0 }),
            Fauna::Turtle(_) => turtle::step_sound(baby),
            Fauna::PolarBear(_) => polar_bear::step_sound(),
            Fauna::Panda(_) => panda::step_sound(data),
        }
    }

    pub fn is_food(&self, item: u32) -> bool {
        match self {
            Fauna::Wolf(_) => wolf::is_food(item),
            Fauna::Bee(_) => bee::is_food(item),
            Fauna::Turtle(_) => turtle::is_food(item),
            Fauna::Cat(_) => cat::is_food(item),
            Fauna::Ocelot(_) => ocelot::is_food(item),
            Fauna::Parrot(_) | Fauna::PolarBear(_) => false,
            Fauna::Fox(_) => fox::is_food(item),
            Fauna::Panda(_) => panda::is_food(item),
        }
    }

    pub fn max_head_x_rot(&self, data: &SynchedData) -> Option<i32> {
        match self {
            Fauna::Wolf(_) => pet::in_sitting_pose(data).then_some(wolf::SITTING_HEAD_X_ROT),
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => None,
        }
    }

    pub fn remove_when_far_away(&self, data: &SynchedData, tick_count: i32) -> bool {
        match self {
            Fauna::Cat(_) => !is_tame(data) && tick_count > cat::DESPAWN_AGE,
            Fauna::Ocelot(_) => !ocelot::trusting(data) && tick_count > ocelot::DESPAWN_AGE,
            Fauna::Wolf(_) | Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => false,
        }
    }

    pub fn max_cluster_size(&self) -> Option<i32> {
        match self {
            Fauna::Wolf(_) => Some(wolf::MAX_CLUSTER_SIZE),
            Fauna::Bee(_) | Fauna::Turtle(_) | Fauna::Cat(_) | Fauna::Ocelot(_) | Fauna::Parrot(_) | Fauna::Fox(_) | Fauna::PolarBear(_) | Fauna::Panda(_) => None,
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Fauna::Wolf(wolf) => wolf.save(data, put),
            Fauna::Bee(bee) => bee.save(data, put),
            Fauna::Turtle(turtle) => turtle.state.save(data, put),
            Fauna::Cat(cat) => cat.save(data, put),
            Fauna::Ocelot(_) => ocelot::Ocelot::save(data, put),
            Fauna::Parrot(parrot) => parrot.save(data, put),
            Fauna::Fox(_) => fox::Fox::save(data, put),
            Fauna::PolarBear(bear) => bear.save(put),
            Fauna::Panda(_) => panda::save(data, put),
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, (living, block): (&mut Living, [i32; 3])) {
        match self {
            Fauna::Wolf(wolf) => wolf.load(tag, data, living),
            Fauna::Bee(bee) => bee.load(tag, data),
            Fauna::Turtle(turtle) => turtle.state.load(tag, data, block),
            Fauna::Cat(cat) => cat.load(tag, data),
            Fauna::Ocelot(_) => ocelot::Ocelot::load(tag, data),
            Fauna::Parrot(parrot) => parrot.load(tag, data),
            Fauna::Fox(_) => fox::Fox::load(tag, data),
            Fauna::PolarBear(bear) => bear.load(tag),
            Fauna::Panda(_) => panda::load(tag, data),
        }
    }
}


pub fn is_polar_bear(fauna: &Fauna) -> bool {
    matches!(fauna, Fauna::PolarBear(_))
}

pub fn ambient_interval(kind: &MobKind) -> i32 {
    match kind {
        MobKind::Fauna(Fauna::Turtle(_)) => turtle::AMBIENT_INTERVAL,
        MobKind::Fauna(Fauna::Ocelot(_)) => ocelot::AMBIENT_INTERVAL,
        _ => super::ANIMAL_AMBIENT_INTERVAL,
    }
}

pub fn stride(kind: &MobKind) -> Option<f32> {
    matches!(kind, MobKind::Fauna(Fauna::Turtle(_))).then_some(turtle::STRIDE)
}

pub fn falls_in_love(kind: &MobKind, data: &SynchedData) -> bool {
    let zombie_horse = matches!(kind, MobKind::Equine(equine) if equine.breed.mob_controllable());
    !zombie_horse && !matches!(kind, MobKind::HappyGhast(_)) && (!matches!(kind, MobKind::Fauna(Fauna::Turtle(_))) || !turtle::has_egg(data))
}

pub fn register_goals(mob: &mut MobState) {
    let MobKind::Fauna(fauna) = &mob.kind else {
        return;
    };
    match fauna {
        Fauna::Wolf(_) => wolf::register_goals(mob),
        Fauna::Bee(_) => bee::register_goals(mob),
        Fauna::Turtle(_) => turtle::register_goals(mob),
        Fauna::Cat(_) => cat::register_goals(mob),
        Fauna::Ocelot(_) => ocelot::register_goals(mob),
        Fauna::Parrot(_) => parrot::register_goals(mob),
        Fauna::PolarBear(_) => polar_bear::register_goals(mob),
        Fauna::Panda(_) => panda::register_goals(mob),
        Fauna::Fox(_) => {}
    }
}

pub fn reassess_shy_goal(mob: &mut MobState, data: &SynchedData) {
    match mob.kind {
        MobKind::Fauna(Fauna::Cat(_)) => cat::reassess_tame_goals(mob, is_tame(data)),
        MobKind::Fauna(Fauna::Ocelot(_)) => ocelot::reassess_trusting_goals(mob, ocelot::trusting(data)),
        MobKind::Fauna(Fauna::Fox(_)) => fox::set_target_goals(mob, data),
        _ => {}
    }
}
