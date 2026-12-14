use calcite_data::BlockState;
use calcite_java::mth;
use calcite_physics::{HitResult, state_collision_shape};
use calcite_random::RandomSource;

use super::{Phase, set_hooked, state_mut};
use crate::game::entities::{projectile_land, shot};
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::game::entities::flying::{PlayerMark, alive, hook_airspace};
use crate::game::entities::members::Member;
use crate::game::entities::projectile::{self, Candidate, Hit, Party};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;
use crate::game::play::body::Place;
use crate::world::World;

const MAX_LIFE: i32 = 1200;
const MAX_OUT_OF_WATER: i32 = 10;
const MAX_OWNER_DISTANCE_SQR: f64 = 1024.0;
const GRAVITY: f64 = 0.03f32 as f64;
const INERTIA: f64 = 0.92;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const LANDING_DRAG: [f64; 3] = [0.3, 0.2, 0.3];
const BOB_DRAG: f64 = 0.9;
const BOB_FORCE: f64 = 0.2;
const MIN_FORCE: f64 = 0.01;
const FORCE_PUSH: f64 = 0.1;
const BITE_PULL: f64 = -0.1;
const HOOKED_HEIGHT: f64 = 0.8;
const BORDER_BOUNCE: f64 = 0.2;
const FISHING_ROD: &str = "minecraft:fishing_rod";
const LILY_PAD: &str = "minecraft:lily_pad";
const NEUTRAL: i32 = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenWater {
    Above,
    Inside,
    Invalid,
}

fn item_id(name: &str) -> u32 {
    calcite_data::registry("minecraft:item").and_then(|items| items.id_of(name)).expect("vanilla has the item") as u32
}

fn hooked_position(member: Member, store: &Entities, marks: &[PlayerMark]) -> Option<[f64; 3]> {
    match member {
        Member::Player(connection) => marks
            .iter()
            .find(|mark| mark.connection == connection && mark.alive && !mark.spectator)
            .map(|mark| [mark.position[0], mark.area.min[1] + (mark.area.max[1] - mark.area.min[1]) * HOOKED_HEIGHT, mark.position[2]]),
        Member::Entity(id) => store.get(id).filter(|entity| alive(entity)).map(|entity| {
            let [x, y, z] = entity.body.position;
            [x, y + f64::from(entity.size().height) * HOOKED_HEIGHT, z]
        }),
    }
}

fn stops_fishing(entity: &Entity, owner: Option<&PlayerMark>) -> bool {
    let rod = item_id(FISHING_ROD);
    let Some(owner) = owner.filter(|owner| owner.alive && !owner.spectator) else {
        return true;
    };
    let holds = owner.hands.contains(&rod);
    let [x, y, z] = entity.body.position;
    let [ox, oy, oz] = owner.position;
    let distance = (x - ox) * (x - ox) + (y - oy) * (y - oy) + (z - oz) * (z - oz);
    !holds || distance > MAX_OWNER_DISTANCE_SQR
}

pub fn tick(entity: &mut Entity, store: &Entities, (world, level): (&World, usize), marks: &[PlayerMark]) -> Vec<Effect> {
    let mut effects = Vec::new();
    let old_position = entity.body.position;
    let owner = marks.iter().find(|mark| mark.entity_id == state_mut(entity).owner_id);
    if !state_mut(entity).has_been_shot {
        let owner = state_mut(entity).owner;
        effects.push(shot(entity, Some(owner)));
    }
    state_mut(entity).has_been_shot = true;
    let party = owner.map(|mark| hook_airspace(&world.levels[level], store, marks).party_of(Member::Player(mark.connection)));
    let hook = state_mut(entity);
    if !hook.left_owner {
        let area = entity.body.area(entity.size());
        state_mut(entity).left_owner = projectile::left_party(party.as_ref(), &area, entity.body.delta);
    }
    entity.base_tick(&world.levels[level], &mut effects);
    if owner.is_none() || stops_fishing(entity, owner) {
        entity.removed = true;
        return effects;
    }
    let place_level = &world.levels[level];
    if entity.body.on_ground {
        let hook = state_mut(entity);
        hook.life += 1;
        if hook.life >= MAX_LIFE {
            entity.removed = true;
            return effects;
        }
    } else {
        state_mut(entity).life = 0;
    }
    let block = entity.body.position.map(mth::floor);
    let fluid = place_level.fluid(block);
    let liquid_height = if fluid.kind().is_water() {
        let above = place_level.fluid([block[0], block[1] + 1, block[2]]);
        if above.kind().is_water() { 1.0 } else { fluid.own_height() }
    } else {
        0.0
    };
    let in_water = liquid_height > 0.0;
    match state_mut(entity).phase {
        Phase::Flying => {
            if state_mut(entity).hooked.is_some() {
                entity.body.delta = [0.0; 3];
                state_mut(entity).phase = Phase::HookedInEntity;
                return effects;
            }
            if in_water {
                entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * LANDING_DRAG[axis]);
                state_mut(entity).phase = Phase::Bobbing;
                return effects;
            }
            effects.extend(check_collision(entity, store, place_level, marks, party.as_ref()));
        }
        Phase::HookedInEntity => {
            if let Some(member) = state_mut(entity).hooked {
                match hooked_position(member, store, marks) {
                    Some(position) => entity.body.position = position,
                    None => {
                        set_hooked(entity, None);
                        state_mut(entity).phase = Phase::Flying;
                    }
                }
            }
            return effects;
        }
        Phase::Bobbing => bob(entity, place_level, block, liquid_height, in_water, &mut effects),
    }
    if !fluid.kind().is_water() && !entity.body.on_ground && state_mut(entity).hooked.is_none() {
        entity.apply_gravity(GRAVITY);
    }
    let size = entity.size();
    let place = Place { world, level, size };
    let physique = physique(entity);
    let delta = entity.body.delta;
    entity.body.move_by(&place, &physique, delta);
    entity.apply_block_effects(world, level, old_position, &mut effects);
    entity.body.rotation = projectile::turned(entity.body.rotation, entity.body.delta);
    if state_mut(entity).phase == Phase::Flying && (entity.body.on_ground || entity.body.collisions()[1]) {
        entity.body.delta = [0.0; 3];
    }
    entity.body.delta = entity.body.delta.map(|axis| axis * INERTIA);
    effects
}

fn check_collision(entity: &mut Entity, store: &Entities, level: &crate::world::Level, marks: &[PlayerMark], party: Option<&Party<Member>>) -> Vec<Effect> {
    let airspace = hook_airspace(level, store, marks);
    let left_owner = state_mut(entity).left_owner;
    let owner_root = party.map(|party| party.root);
    let can_hit = |candidate: &Candidate<Member>| left_owner || owner_root.is_none_or(|root| root != candidate.root);
    let area = entity.body.area(entity.size());
    let context = projectile::collision_context(entity);
    let hit: Hit<Member> =
        projectile::hit_on_move(&airspace, (entity.body.position, entity.body.delta), &area, projectile::margin(entity.tick_count), &context, can_hit);
    match &hit {
        HitResult::Entity(struck) => {
            if let Some(deflection) = projectile::deflected(entity, &struck.entity) {
                return deflection;
            }
            let id = match struck.entity.target {
                Member::Player(connection) => marks.iter().find(|mark| mark.connection == connection).map_or(0, |mark| mark.entity_id),
                Member::Entity(id) => id,
            };
            let redirect = projectile::redirected_entity(&hit).map(|target| Effect::Redirect(target, Some(state_mut(entity).owner)));
            set_hooked(entity, Some((struck.entity.target, id)));
            redirect.into_iter().chain(projectile_land(entity, &hit, level)).collect()
        }
        HitResult::Block(block) if !block.world_border && !level.block(block.pos).is_air() => {
            let length = entity.body.delta.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
            let distance = block.location.iter().zip(entity.body.position).map(|(to, from)| (to - from) * (to - from)).sum::<f64>().sqrt();
            let impact = projectile::block_impact(entity, block);
            entity.body.delta = entity.body.delta.map(|axis| if length < f64::from(1.0e-5f32) { 0.0 } else { axis / length * distance });
            std::iter::once(impact).chain(projectile_land(entity, &hit, level)).collect()
        }
        HitResult::Block(block) if block.world_border => {
            projectile::deflect_back(entity, [BORDER_BOUNCE; 3]);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn bob(entity: &mut Entity, level: &crate::world::Level, block: [i32; 3], liquid_height: f32, in_water: bool, effects: &mut Vec<Effect>) {
    let [mx, my, mz] = entity.body.delta;
    let mut force = entity.body.position[1] + my - f64::from(block[1]) - f64::from(liquid_height);
    if force.abs() < MIN_FORCE {
        force += force.signum() * FORCE_PUSH;
    }
    let pull = f64::from(entity.random.next_float());
    entity.body.delta = [mx * BOB_DRAG, my - force * pull * BOB_FORCE, mz * BOB_DRAG];
    let hook = state_mut(entity);
    if hook.nibble <= 0 && hook.time_until_hooked <= 0 {
        hook.open_water = true;
    } else {
        hook.open_water = hook.open_water && hook.out_of_water_time < MAX_OUT_OF_WATER && open_water(level, block);
    }
    if in_water {
        let seed = (entity.uuid as u64 as i64) ^ level.game_time();
        let hook = state_mut(entity);
        hook.out_of_water_time = (hook.out_of_water_time - 1).max(0);
        if hook.biting {
            hook.synchronized.set_seed(seed);
            let pull = f64::from(hook.synchronized.next_float()) * f64::from(hook.synchronized.next_float());
            entity.body.delta[1] += BITE_PULL * pull;
        }
        super::reeling::catching_fish(entity, level, block, effects);
    } else {
        let hook = state_mut(entity);
        hook.out_of_water_time = (hook.out_of_water_time + 1).min(MAX_OUT_OF_WATER);
    }
}

fn open_water_of(state: BlockState) -> OpenWater {
    if state.is_air() || state.block().name() == LILY_PAD {
        return OpenWater::Above;
    }
    let fluid = state.fluid_state();
    if fluid.kind().is_water() && fluid.is_source() && state_collision_shape(state).is_empty() { OpenWater::Inside } else { OpenWater::Invalid }
}

fn open_water(level: &crate::world::Level, [x, y, z]: [i32; 3]) -> bool {
    let mut previous = OpenWater::Invalid;
    for dy in -1..=2 {
        let mut layer: Option<OpenWater> = None;
        for dx in -2..=2 {
            for dz in -2..=2 {
                let found = open_water_of(level.block([x + dx, y + dy, z + dz]));
                layer = Some(match layer {
                    Some(held) if held != found => OpenWater::Invalid,
                    _ => found,
                });
            }
        }
        let layer = layer.unwrap_or(OpenWater::Invalid);
        match layer {
            OpenWater::Above if previous == OpenWater::Invalid => return false,
            OpenWater::Inside if previous == OpenWater::Above => return false,
            OpenWater::Invalid => return false,
            _ => {}
        }
        previous = layer;
    }
    true
}

pub(super) fn sees_sky(level: &crate::world::Level, pos: [i32; 3]) -> bool {
    level.can_see_sky(pos)
}


pub(super) fn sound(name: &str, position: [f64; 3], volume: f32, pitch: f32) -> Effect {
    Effect::Sound(Footstep { sound: sound_id(name).into(), volume, pitch, position }, NEUTRAL)
}

pub fn physique(entity: &Entity) -> crate::game::play::body::Physique {
    crate::game::entities::landing::inert_physique(entity, GRAVITY, MOVEMENT_OFFSET)
}
