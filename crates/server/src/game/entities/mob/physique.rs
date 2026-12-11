use calcite_data::attribute_ids::GRAVITY;

use super::{MobKind, mob_mut};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vibration_source;
use crate::game::entities::wetness::motion_volume;
use crate::game::play::body::{Afflicted, Footstep, Grip, Motion, Physique, StepSound, WingBeat, bounce_sound};
use crate::game::sounds::BLOCKS;
use calcite_random::RandomSource;

const SWIM_PITCH_SPREAD: f32 = 0.4;
const CONTROLLED_SWIM_VOLUME: f32 = 0.4;
use crate::world::game_events::Context;

pub fn is_crouching(entity: &Entity) -> bool {
    if super::fauna::is_fox(entity) {
        return super::fauna::fox_crouching(entity);
    }
    entity.data.crouching()
}

pub fn gravity(entity: &Entity) -> f64 {
    entity.gravity(super::state(entity).map_or(0.0, |mob| match &mob.kind {
        MobKind::Aquatic(aquatic) => aquatic.default_gravity().unwrap_or_else(|| mob.living.attributes.value(GRAVITY)),
        _ => mob.living.attributes.value(GRAVITY),
    }))
}

const TURTLE_SWIM_LOUDNESS: f32 = 1.5;

pub fn motion_effects(entity: &mut Entity) -> Vec<Effect> {
    let motions: Vec<Motion> = entity.body.take_motions().collect();
    if motions.is_empty() {
        return Vec::new();
    }
    let silent = entity.data.boolean(SILENT);
    let source = mob_mut(&mut entity.behavior).sound_source();
    let swim = mob_mut(&mut entity.behavior).swim_sound();
    let vibrating = vibration_source(entity);
    let mut effects = Vec::new();
    for motion in motions {
        match motion {
            Motion::Stepped(step) if !silent => effects.push(Effect::Sound(step, source)),
            Motion::SteppedOn { state, above, position } => {
                let steps = super::equine::step_sounds(entity, state, above, position);
                effects.extend(steps.into_iter().filter(|_| !silent).map(|step| Effect::Sound(step, source)));
            }
            Motion::Swam { volume, position } => {
                let volume = entity.wetness.controller_motion.map_or(volume, |motion| motion_volume(motion, CONTROLLED_SWIM_VOLUME));
                let volume = if super::is_turtle(entity) { volume * TURTLE_SWIM_LOUDNESS } else { volume };
                let (sound, volume) = super::equine::swim_sound(entity, volume).unwrap_or((swim, volume));
                let pitch = 1.0 + (entity.random.next_float() - entity.random.next_float()) * SWIM_PITCH_SPREAD;
                if !silent {
                    effects.push(Effect::Sound(Footstep { sound: sound.into(), volume, pitch, position }, source));
                }
            }
            Motion::Chimed(position) => {
                let chime = entity.body.chime(entity.tick_count, position, || entity.random.next_float());
                effects.extend(chime.filter(|_| !silent).map(|chime| Effect::Sound(chime, source)));
            }
            Motion::Bounced(pos) => effects.push(Effect::Sound(bounce_sound(pos), BLOCKS)),
            Motion::Vibrated { event, position, affected } => {
                effects.push(Effect::GameEvent(event, position, Context::of(Some(vibrating), affected)));
            }
            _ => {}
        }
    }
    effects
}

pub fn physique(entity: &Entity) -> Physique {
    let physique = own_physique(entity);
    if entity.vehicle.is_some() { physique.emitting_nothing() } else { physique }
}

fn own_physique(entity: &Entity) -> Physique {
    let gravity = gravity(entity);
    let mob = super::state(entity).expect("only mobs have a mob physique");
    let step = match &mob.kind {
        MobKind::Nether(nether) => super::nether::step_sound(nether, entity.in_lava()),
        _ if super::hostile::sulfur_swallowed(entity) => StepSound::Silent,
        _ => mob.step_sound(&entity.data),
    };
    let immersion = entity.wetness.immersion(entity.fluid_jump_threshold());
    let physique = Physique::living(&mob.living.attributes, gravity, step)
        .immersed(immersion, Afflicted::of(&mob.living.effects))
        .colliding(entity.collider())
        .after_powder_snow(entity.was_in_powder_snow)
        .jumping_by_flag(mob.living.jumping)
        .striding(super::fauna::stride(&mob.kind).or_else(|| super::nether::stride(&mob.kind)).or_else(|| super::hostile::stride(&mob.kind)))
        .crouched(is_crouching(entity))
        .sprinting_by_flag(entity.data.sprinting())
        .swimming_by_flag(entity.data.swimming())
        .discarding_friction(mob.living.discard_friction)
        .passing_through(entity.no_physics)
        .climbing_by_rule(climbing(entity, &mob.kind));
    let physique = match &mob.kind {
        MobKind::Hostile(hostile) if hostile.climbs() => physique,
        MobKind::Hostile(super::hostile::Hostile::Phantom(_)) => physique.ignoring_falls().flapping(super::hostile::phantom_flapping(entity)),
        _ => physique,
    };
    if super::hostile::sulfur_swallowed(entity) {
        return physique.stepless().omnidirectional();
    }
    if super::allay::is_allay(entity) {
        return physique.ignoring_falls().flapping(true);
    }
    if let MobKind::Fauna(super::fauna::Fauna::Parrot(parrot)) = &mob.kind {
        return physique.omnidirectional().ignoring_falls().beating(super::fauna::parrot_wing_beat(parrot));
    }
    if super::fauna::flaps(entity) {
        return physique
            .omnidirectional()
            .ignoring_falls()
            .flapping(super::fauna::flapping(entity));
    }
    let physique = match &mob.kind {
        MobKind::Equine(equine) if equine.breed == super::equine::Breed::Skeleton => physique.slowed_in_water(super::equine::SKELETON_WATER_SLOW_DOWN),
        MobKind::Fauna(fauna) if super::fauna::is_polar_bear(fauna) => physique.slowed_in_water(super::fauna::POLAR_BEAR_WATER_SLOW_DOWN),
        _ => physique,
    };
    match &mob.kind {
        MobKind::HappyGhast(_) => physique.ignoring_falls(),
        MobKind::Chicken(chicken) => physique.beating(WingBeat { speed: chicken.flap_speed, sound: None }),
        MobKind::Bat(_) => physique.ignoring_falls().flapping(super::bat::flapping(entity)).emitting_events(),
        MobKind::Aquatic(aquatic) if aquatic.quiet_steps() => physique.emitting_events(),
        MobKind::Hostile(hostile) if hostile.quiet_steps() => physique.emitting_events(),
        MobKind::Guardian(_) => physique.emitting_events(),
        MobKind::Golem(golem) if golem.silent_steps() => physique.emitting_nothing(),
        MobKind::Nether(nether) if nether.ignores_falls() => physique.ignoring_falls(),
        MobKind::Nether(nether) if nether.stands_on_lava() && entity.in_lava() => physique.resetting_falls().standing_on_lava(),
        MobKind::Nether(nether) if nether.stands_on_lava() => physique.standing_on_lava(),
        _ => physique,
    }
}

pub fn grip(entity: &Entity) -> Grip {
    Grip::living(super::state(entity).and_then(|mob| climbing(entity, &mob.kind)))
}

fn climbing(entity: &Entity, kind: &MobKind) -> Option<bool> {
    match kind {
        MobKind::Hostile(hostile) if hostile.climbs() => return Some(super::hostile::climbing(&entity.data)),
        MobKind::Hostile(super::hostile::Hostile::Phantom(_)) => return Some(false),
        _ => {}
    }
    let own_flight = super::hostile::sulfur_swallowed(entity) || super::allay::is_allay(entity) || matches!(kind, MobKind::Fauna(super::fauna::Fauna::Parrot(_))) || super::fauna::flaps(entity);
    match kind {
        _ if own_flight => None,
        MobKind::HappyGhast(_) => Some(false),
        MobKind::Nether(nether) if nether.ignores_falls() => Some(false),
        _ => None,
    }
}
