use calcite_random::RandomSource;

use super::{MobKind, mob_mut};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};

const IDLE_BEFORE_DESPAWN: i32 = 600;
const IDLE_DESPAWN_CHANCE: i32 = 800;

pub fn remove_when_far_away(kind: &MobKind, (data, tick_count): (&SynchedData, i32), distance_sqr: f64) -> bool {
    match kind {
        MobKind::Raider(raider) => raider.raid.is_none() && raider.patrol.remove_when_far_away(distance_sqr),
        MobKind::Fauna(fauna) => fauna.remove_when_far_away(data, tick_count),
        MobKind::Pig(_) | MobKind::Cow(_) | MobKind::Mooshroom(_) | MobKind::Sheep(_) | MobKind::Rabbit(_) | MobKind::Armadillo(_) | MobKind::Goat(_) | MobKind::Sniffer(_) | MobKind::Frog(_) | MobKind::Villager(_) | MobKind::Trader(_) | MobKind::HappyGhast(_) => false,
        MobKind::Chicken(chicken) => chicken.jockey,
        MobKind::Equine(equine) => equine.breed.mob_controllable(),
        MobKind::Aquatic(_) | MobKind::Axolotl(_) | MobKind::Nautilus(_) => true,
        MobKind::Zombie(zombie) => zombie.villager.as_deref().is_none_or(super::zombie_villager::ZombieVillager::remove_when_far_away),
        MobKind::Hostile(super::hostile::Hostile::Warden(_)) => false,
        MobKind::Hostile(_) | MobKind::Guardian(_) | MobKind::Bat(_) => true,
        MobKind::Allay(_) | MobKind::Golem(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => false,
        MobKind::Nether(nether) => nether.removed_when_far_away(),
    }
}

pub fn requires_custom_persistence(entity: &Entity) -> bool {
    let Behavior::Mob(mob) = &entity.behavior else {
        return false;
    };
    entity.vehicle.is_some()
        || entity.leash.is_some_and(|leash| leash.holder().is_some())
        || super::aquatic::from_bucket(&mob.kind, &entity.data)
        || matches!(mob.kind, MobKind::Axolotl(_)) && super::axolotl::from_bucket(&entity.data)
        || super::hostile::carries_block(entity)
        || super::hostile::sulfur_persists(entity)
        || super::nautilus::requires_custom_persistence(entity)
        || matches!(&mob.kind, MobKind::Raider(raider) if raider.raid.is_some())
}

pub fn check_despawn(entity: &mut Entity, witnesses: &[[f64; 3]], peaceful: bool) -> bool {
    if !super::is_mob(entity) {
        return false;
    }
    if super::dragon::is_dragon(entity) {
        return false;
    }
    let definition = entity.definition();
    if peaceful && !definition.peaceful {
        return true;
    }
    if super::hostile::is_wither(entity) {
        mob_mut(&mut entity.behavior).living.no_action_time = 0;
        return false;
    }
    let (despawn, keep) = (definition.despawn_distance, definition.no_despawn_distance);
    let custom_persistence = requires_custom_persistence(entity);
    let position = entity.body.position;
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return false;
    };
    let fish = matches!(mob.kind, MobKind::Aquatic(super::aquatic::Aquatic::Fish(_)) | MobKind::Axolotl(_));
    let persistent = mob.persistence_required || custom_persistence;
    if witnesses.is_empty() {
        return false;
    }
    let distance = witnesses.iter().fold(f64::INFINITY, |best, witness| {
        let [dx, dy, dz] = [0, 1, 2].map(|axis| witness[axis] - position[axis]);
        let distance = dx * dx + dy * dy + dz * dz;
        if distance < best { distance } else { best }
    });
    let far = remove_when_far_away(&mob.kind, (&entity.data, entity.tick_count), distance) && !(fish && entity.custom_name.is_some());
    if !persistent && distance > f64::from(despawn * despawn) && far {
        return true;
    }
    let keep_sqr = f64::from(keep * keep);
    if !persistent
        && mob.living.no_action_time > IDLE_BEFORE_DESPAWN
        && entity.random.next_int_bounded(IDLE_DESPAWN_CHANCE) == 0
        && distance > keep_sqr
        && far
    {
        return true;
    }
    if distance < keep_sqr {
        mob.living.no_action_time = 0;
    }
    false
}
