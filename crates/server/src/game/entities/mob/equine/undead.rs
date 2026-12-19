use calcite_ai::{SkeletonTrapGoal, TrapView};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::view::MobCtx;
use super::super::{MobKind, MobState, mob_mut};
use super::steed::{TAME, tamed};
use super::{Breed, equine};
use crate::game::entities::Entities;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::sounds::sound_id;

pub const HORSEMEN: usize = 3;
const TRAP_PRIORITY: i32 = 1;
const TRAP_MAX_LIFE: i32 = 18000;
const PUSH_SPREAD: f64 = 1.1485;
const SKELETON_TRAP: &str = "SkeletonTrap";
const SKELETON_TRAP_TIME: &str = "SkeletonTrapTime";
const GROUND_SWIM_VOLUME: f32 = 0.3;
const AIR_SWIM_VOLUME: f32 = 0.1;
const SWIM_VOLUME_SCALE: f32 = 25.0;
const GALLOP_START: i32 = 5;
const GALLOP_EVERY: i32 = 3;
const STEP_WATER: &str = "minecraft:entity.skeleton_horse.step_water";
const GALLOP_WATER: &str = "minecraft:entity.skeleton_horse.gallop_water";
const SWIM: &str = "minecraft:entity.skeleton_horse.swim";

#[derive(Default)]
pub struct Trap {
    pub armed: bool,
    pub time: i32,
}

impl Trap {
    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(SKELETON_TRAP, Tag::Byte(i8::from(self.armed)));
        put(SKELETON_TRAP_TIME, Tag::Int(self.time));
    }
}

pub struct TrapSpring {
    pub pushes: Option<[[f64; 2]; HORSEMEN]>,
}

pub fn load_trap(mob: &mut MobState, tag: &Compound) {
    let MobKind::Equine(equine) = &mut mob.kind else {
        return;
    };
    if equine.breed != Breed::Skeleton {
        return;
    }
    let armed = tag.boolean(SKELETON_TRAP).unwrap_or(false);
    set_trap(mob, armed);
    if let MobKind::Equine(equine) = &mut mob.kind {
        equine.trap.time = tag.int(SKELETON_TRAP_TIME).unwrap_or(0);
    }
}

pub fn set_trap(mob: &mut MobState, armed: bool) {
    let MobKind::Equine(equine) = &mut mob.kind else {
        return;
    };
    if equine.trap.armed == armed {
        return;
    }
    equine.trap.armed = armed;
    if armed {
        mob.selectors.goals.add_goal(TRAP_PRIORITY, Box::new(SkeletonTrapGoal));
    } else {
        mob.selectors.goals.take_where(|goal| goal.springs_trap());
    }
}

pub fn disarm(entity: &mut Entity) {
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    mob.selectors.goals.take_where(|goal| goal.springs_trap());
    if let Some(ageable) = mob.kind.ageable_mut() {
        ageable.set_age(data, 0);
    }
}

pub fn tame_adult(entity: &mut Entity) {
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    mob.persistence_required = true;
    super::steed::set_flag(data, TAME, true);
    if let Some(ageable) = mob.kind.ageable_mut() {
        ageable.set_age(data, 0);
    }
}

pub fn arm_trap(entity: &mut Entity) {
    set_trap(mob_mut(&mut entity.behavior), true);
    let Entity { data, behavior, .. } = entity;
    if let Some(ageable) = mob_mut(behavior).kind.ageable_mut() {
        ageable.set_age(data, 0);
    }
}

pub fn trap_expired(entity: &mut Entity) -> bool {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return false;
    };
    let persistent = mob.persistence_required;
    let MobKind::Equine(equine) = &mut mob.kind else {
        return false;
    };
    if persistent || !equine.trap.armed {
        return false;
    }
    let time = equine.trap.time;
    equine.trap.time += 1;
    time >= TRAP_MAX_LIFE
}

pub fn swim_sound(entity: &mut Entity, volume: f32) -> Option<(u32, f32)> {
    if equine(entity)?.breed != Breed::Skeleton {
        return None;
    }
    let on_ground = entity.body.on_ground;
    let carrying = !entity.passengers.is_empty();
    let steed = super::steed_mut(entity);
    let sound = match (on_ground, carrying) {
        (false, _) => SWIM,
        (true, false) => STEP_WATER,
        (true, true) => {
            steed.gallop_counter += 1;
            let counter = steed.gallop_counter;
            if counter > GALLOP_START && counter % GALLOP_EVERY == 0 {
                GALLOP_WATER
            } else if counter <= GALLOP_START {
                STEP_WATER
            } else {
                SWIM
            }
        }
    };
    let volume = if on_ground { GROUND_SWIM_VOLUME } else { AIR_SWIM_VOLUME.min(volume * SWIM_VOLUME_SCALE) };
    Some((sound_id(sound), volume))
}

pub fn touched(entity: &mut Entity) {
    if equine(entity).is_some_and(|equine| equine.breed.mob_controllable()) {
        mob_mut(&mut entity.behavior).persistence_required = true;
    }
}

pub fn can_be_leashed(entity: &Entity, store: &Entities) -> bool {
    let Some(equine) = equine(entity) else {
        return true;
    };
    if !equine.breed.mob_controllable() || equine.breed == Breed::Zombie && tamed(&entity.data) {
        return true;
    }
    !super::super::steering::mob_controlled(entity, store)
}

impl TrapView for MobCtx<'_> {
    fn alive_player_within(&self, range: f64) -> bool {
        let position = self.me.body.position;
        self.players.iter().any(|player| !player.spectator && player.glimpse.alive && player.glimpse.distance_to_sqr(position) < range * range)
    }

    fn spring_trap(&mut self) {
        if let Some(horse) = self.steed.as_mut() {
            horse.trap.armed = false;
            horse.flags |= TAME;
        }
        let skeleton = calcite_data::entity_type_id("minecraft:skeleton").expect("vanilla has skeletons");
        let pushes = crate::game::spawn_eggs::can_spawn(skeleton, self.me.world.difficulty).then(|| {
            std::array::from_fn(|_| [self.random.triangle(0.0, PUSH_SPREAD), self.random.triangle(0.0, PUSH_SPREAD)])
        });
        self.effects.push(Effect::SpringTrap(Box::new(TrapSpring { pushes })));
    }
}
