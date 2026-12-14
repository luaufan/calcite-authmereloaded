use calcite_math::JavaFloat;
use calcite_data::Direction;
use calcite_nbt::Tag;
use calcite_physics::HitResult;
use calcite_random::RandomSource;

use super::flight::{self, Airspace, Candidate, Hit, Party};
use super::{collision_context, state};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::members::Member;
use crate::game::entities::load_codecs::uuid;
use crate::game::entities::shot;
use crate::game::entities::tick::Effect;
use crate::game::value_input::Input;
use crate::world::Level;

pub const GRAVITY: f64 = 0.04;
const SPEED: f64 = 0.15;
const STEERING: f64 = 0.2;
const TARGET_GAIN: f64 = 1.025;
const MAX_TARGET_DELTA: f64 = 1.0;
const CLOSE_ENOUGH_SQR: f64 = 4.0;
const FIRST_STEPS: i32 = 10;
const STEP_ROLLS: i32 = 5;
const STEPS_PER_ROLL: i32 = 10;
const RETRIES: i32 = 5;
const TURN_SPEED: f32 = 0.5;
const HALF: f64 = 0.5;
const TOWARDS: [(Direction, Direction); 3] = [(Direction::East, Direction::West), (Direction::Up, Direction::Down), (Direction::South, Direction::North)];

#[derive(Clone, Debug, Default)]
pub struct Bullet {
    pub target: Option<u128>,
    pub direction: Option<Direction>,
    pub steps: i32,
    pub target_delta: [f64; 3],
}

pub struct Aim {
    pub active: bool,
    pub position: [f64; 3],
    pub height: f32,
}

impl Bullet {
    pub fn load(&mut self, input: &mut Input) {
        self.steps = input.int_or("Steps", 0);
        self.target_delta = ["TXD", "TYD", "TZD"].map(|key| input.double_or(key, 0.0));
        self.direction = input.numeric("Dir").and_then(Tag::byte_value).map(|value| Direction::ALL[(i32::from(value) % 6).unsigned_abs() as usize]);
        self.target = input.read("Target", uuid);
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        if let Some(target) = self.target {
            put("Target", Tag::from_uuid(target));
        }
        if let Some(direction) = self.direction {
            put("Dir", Tag::Byte(direction as i8));
        }
        put("Steps", Tag::Int(self.steps));
        let [x, y, z] = self.target_delta;
        put("TXD", Tag::Double(x));
        put("TYD", Tag::Double(y));
        put("TZD", Tag::Double(z));
    }
}

pub fn bullet_of(entity: &Entity) -> Option<&Bullet> {
    match &entity.behavior {
        Behavior::Projectile(projectile) => projectile.bullet.as_ref(),
        _ => None,
    }
}

fn bullet_mut(entity: &mut Entity) -> &mut Bullet {
    state(entity).bullet.as_mut().expect("only shulker bullets steer")
}

pub fn launch(entity: &mut Entity, level: &Level, (owner, owner_id): (u128, i32), center: [f64; 3], (target, aim): (u128, &Aim), avoid: usize) {
    let projectile = state(entity);
    projectile.owner = Some(owner);
    projectile.owner_id = Some(owner_id);
    entity.snap_to(center);
    let bullet = bullet_mut(entity);
    bullet.target = Some(target);
    bullet.direction = Some(Direction::Up);
    select_next_move_direction(entity, level, Some(avoid), aim);
}

fn random_direction(random: &mut impl RandomSource) -> Direction {
    Direction::ALL[random.next_int_bounded(Direction::ALL.len() as i32) as usize]
}

fn select_next_move_direction(entity: &mut Entity, level: &Level, avoid: Option<usize>, aim: &Aim) {
    let y_offset = f64::from(aim.height) * HALF;
    let [x, y, z] = aim.position;
    let target = [x, y + y_offset, z].map(|axis| axis.floor() as i32);
    let position = entity.body.position;
    let mut goal = [f64::from(target[0]) + HALF, f64::from(target[1]) + y_offset, f64::from(target[2]) + HALF];
    let to_center = [0, 1, 2].map(|axis| f64::from(target[axis]) + HALF - position[axis]);
    let mut selection = None;
    if to_center.iter().map(|axis| axis * axis).sum::<f64>() >= CLOSE_ENOUGH_SQR {
        let current = entity.body.block_position();
        let empty = |direction: Direction| level.block(direction.relative(current)).is_air();
        let mut options = Vec::new();
        for (axis, (toward, away)) in TOWARDS.into_iter().enumerate() {
            if avoid == Some(axis) {
                continue;
            }
            if current[axis] < target[axis] && empty(toward) {
                options.push(toward);
            } else if current[axis] > target[axis] && empty(away) {
                options.push(away);
            }
        }
        let mut chosen = random_direction(&mut entity.random);
        if options.is_empty() {
            let mut attempts = RETRIES;
            while !empty(chosen) && attempts > 0 {
                chosen = random_direction(&mut entity.random);
                attempts -= 1;
            }
        } else {
            chosen = options[entity.random.next_int_bounded(options.len() as i32) as usize];
        }
        let step = chosen.offset();
        goal = [0, 1, 2].map(|axis| position[axis] + f64::from(step[axis]));
        selection = Some(chosen);
    }
    let offset = [0, 1, 2].map(|axis| goal[axis] - position[axis]);
    let distance = offset.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
    let target_delta = if distance == 0.0 { [0.0; 3] } else { offset.map(|axis| axis / distance * SPEED) };
    entity.body.needs_sync = true;
    let steps = FIRST_STEPS + entity.random.next_int_bounded(STEP_ROLLS) * STEPS_PER_ROLL;
    let bullet = bullet_mut(entity);
    bullet.direction = selection;
    bullet.target_delta = target_delta;
    bullet.steps = steps;
}

pub fn fly<A: Airspace<Target = Member>>(
    entity: &mut Entity,
    airspace: &A,
    (owner, party): (Option<u128>, Option<&Party<Member>>),
    aim: Option<&Aim>,
    effects: &mut Vec<Effect>,
) -> Hit<Member> {
    if !state(entity).has_been_shot {
        effects.push(shot(entity, owner));
        state(entity).has_been_shot = true;
    }
    if !state(entity).left_owner {
        let area = entity.bounding_box();
        state(entity).left_owner = flight::left_party(party, &area, entity.body.delta);
    }
    entity.base_tick(airspace.level(), effects);
    if aim.is_none() {
        bullet_mut(entity).target = None;
    }
    if aim.is_some_and(|aim| aim.active) {
        let bullet = bullet_mut(entity);
        bullet.target_delta = bullet.target_delta.map(|axis| (axis * TARGET_GAIN).java_clamp(-MAX_TARGET_DELTA, MAX_TARGET_DELTA));
        let wanted = bullet.target_delta;
        let delta = entity.body.delta;
        entity.body.delta = [0, 1, 2].map(|axis| delta[axis] + (wanted[axis] - delta[axis]) * STEERING);
    } else {
        let gravity = entity.gravity(GRAVITY);
        entity.apply_gravity(gravity);
    }
    let left_owner = state(entity).left_owner;
    let owner_root = party.map(|party| party.root);
    let can_hit = |candidate: &Candidate<Member>| (left_owner || owner_root.is_none_or(|root| root != candidate.root)) && !candidate.no_physics;
    let (position, delta) = (entity.body.position, entity.body.delta);
    let area = entity.bounding_box();
    let hit = flight::hit_on_move(airspace, (position, delta), &area, flight::margin(entity.tick_count), &collision_context(entity), can_hit);
    entity.body.position = [0, 1, 2].map(|axis| position[axis] + delta[axis]);
    if let Some((world, level)) = airspace.world()
        && !entity.removed
    {
        entity.apply_block_effects(world, level, position, effects);
    }
    hit
}

pub fn finish<A: Airspace<Target = Member>>(entity: &mut Entity, airspace: &A, hit: Hit<Member>, aim: Option<&Aim>, effects: &mut Vec<Effect>) -> Option<Hit<Member>> {
    let mut landed = flight::lands(&hit, airspace.level()) && !entity.removed;
    if landed
        && let HitResult::Entity(struck) = &hit
        && let Some(deflection) = super::deflected(entity, &struck.entity)
    {
        effects.extend(deflection);
        landed = false;
    }
    entity.body.rotation = flight::towards_movement(entity.body.rotation, entity.body.delta, TURN_SPEED);
    if let Some(aim) = aim {
        steer(entity, airspace.level(), aim);
    }
    landed.then_some(hit)
}

fn steer(entity: &mut Entity, level: &Level, aim: &Aim) {
    let bullet = bullet_mut(entity);
    if bullet.steps > 0 {
        bullet.steps -= 1;
        if bullet.steps == 0 {
            let avoid = bullet.direction.map(Direction::axis);
            select_next_move_direction(entity, level, avoid, aim);
        }
    }
    let Some(direction) = bullet_mut(entity).direction else {
        return;
    };
    let current = entity.body.block_position();
    let axis = direction.axis();
    let target = aim.position.map(|value| value.floor() as i32);
    if level.loaded_and_entity_can_stand_on_face(direction.relative(current), &collision_context(entity), Direction::Up) || current[axis] == target[axis] {
        select_next_move_direction(entity, level, Some(axis), aim);
    }
}
