use calcite_math::JavaFloat;
use calcite_java::mth::{self, DEG_TO_RAD, atan2};
use calcite_physics::{Aabb, BlockHitResult, CollisionContext, EntityHitResult, HitResult, approximate_nearest};
use calcite_random::RandomSource;

use crate::game::entities::tick::Effect;
use crate::world::{Level, World};
use crate::world::interaction::within_bounds;

const SPREAD: f64 = 0.0172275;
const SHORT_VECTOR: f64 = 1.0e-5_f32 as f64;
const QUARTER_TURN: f32 = 90.0;
const ROTATION_LERP: f32 = 0.2;
const HALF_TURN: f32 = 180.0;
const FULL_TURN: f32 = 360.0;
const MAX_PITCH: f32 = 90.0;
const MAX_MARGIN: f32 = 0.3;
const MARGIN_DELAY: i32 = 2;
const MARGIN_TICKS: f32 = 20.0;
const SEARCH_REACH: f64 = 1.0;
const BORDER_INSET: f64 = 1.0e-5_f32 as f64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struck<T> {
    pub target: T,
    pub kind: usize,
}

pub struct Candidate<T> {
    pub struck: Struck<T>,
    pub area: Aabb,
    pub position: [f64; 3],
    pub root: T,
    pub no_physics: bool,
}

pub struct Party<T> {
    pub root: T,
    pub areas: Vec<Aabb>,
}

pub trait Airspace {
    type Target: Copy + PartialEq;

    fn level(&self) -> &Level;
    fn candidates(&self, area: &Aabb) -> Vec<Candidate<Self::Target>>;

    fn redirect(&self, _hit: &Hit<Self::Target>, _owner: Option<u128>) -> Option<Effect> {
        None
    }

    fn world(&self) -> Option<(&World, usize)> {
        None
    }
}

pub type Hit<T> = HitResult<Struck<T>>;

pub fn normalize([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < SHORT_VECTOR { [0.0; 3] } else { [x / length, y / length, z / length] }
}

fn distance_squared(from: [f64; 3], to: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| to[axis] - from[axis]);
    x * x + y * y + z * z
}

pub fn movement_to_shoot(direction: [f64; 3], power: f32, uncertainty: f32, random: &mut impl RandomSource) -> [f64; 3] {
    let spread = SPREAD * f64::from(uncertainty);
    let [x, y, z] = normalize(direction);
    let jitter = [random.triangle(0.0, spread), random.triangle(0.0, spread), random.triangle(0.0, spread)];
    [x + jitter[0], y + jitter[1], z + jitter[2]].map(|axis| axis * f64::from(power))
}

fn degrees(radians: f64) -> f32 {
    mth::rad_to_deg(radians) as f32
}

pub fn heading([x, y, z]: [f64; 3]) -> [f32; 2] {
    let horizontal = (x * x + z * z).sqrt();
    [degrees(atan2(x, z)), pitch(degrees(atan2(y, horizontal)))]
}

fn unwound(mut from: f32, to: f32) -> f32 {
    while to - from < -HALF_TURN {
        from -= FULL_TURN;
    }
    while to - from >= HALF_TURN {
        from += FULL_TURN;
    }
    from
}

pub fn towards_movement([y_old, x_old]: [f32; 2], [x, y, z]: [f64; 3], speed: f32) -> [f32; 2] {
    if x * x + y * y + z * z == 0.0 {
        return [y_old, x_old];
    }
    let horizontal = (x * x + z * z).sqrt();
    let y_rot = degrees(atan2(z, x)) + QUARTER_TURN;
    let x_rot = pitch(degrees(atan2(horizontal, y)) - QUARTER_TURN);
    let (y_from, x_from) = (unwound(y_old, y_rot), unwound(x_old, x_rot));
    [y_from + speed * (y_rot - y_from), pitch(x_from + speed * (x_rot - x_from))]
}

fn pitch(x_rot: f32) -> f32 {
    (x_rot % FULL_TURN).java_clamp(-MAX_PITCH, MAX_PITCH)
}

pub struct Spread {
    offset: f32,
    step: f32,
    direction: f32,
}

impl Spread {
    pub fn new(count: usize, max_angle: f32) -> Spread {
        let step = if count <= 1 { 0.0 } else { 2.0 * max_angle / (count - 1) as f32 };
        Spread { offset: (count.saturating_sub(1) % 2) as f32 * step / 2.0, step, direction: 1.0 }
    }

    pub fn next_angle(&mut self, index: usize) -> f32 {
        let angle = self.offset + self.direction * index.div_ceil(2) as f32 * self.step;
        self.direction = -self.direction;
        angle
    }
}

pub fn aim(x_rot: f32, y_rot: f32, y_offset: f32) -> [f64; 3] {
    let radians = |degrees: f32| f64::from(degrees * DEG_TO_RAD);
    let x = -mth::sin(radians(y_rot)) * mth::cos(radians(x_rot));
    let y = -mth::sin(radians(x_rot + y_offset));
    let z = mth::cos(radians(y_rot)) * mth::cos(radians(x_rot));
    [f64::from(x), f64::from(y), f64::from(z)]
}

pub fn with_source_movement(delta: [f64; 3], [x, y, z]: [f64; 3], source_on_ground: bool) -> [f64; 3] {
    [delta[0] + x, delta[1] + if source_on_ground { 0.0 } else { y }, delta[2] + z]
}

fn lerp_rotation(from: f32, to: f32) -> f32 {
    let from = unwound(from, to);
    from + ROTATION_LERP * (to - from)
}

pub fn turned([y_rot, x_rot]: [f32; 2], delta: [f64; 3]) -> [f32; 2] {
    let [y_target, x_target] = heading(delta);
    [lerp_rotation(y_rot, y_target), pitch(lerp_rotation(x_rot, x_target))]
}

pub fn margin(tick_count: i32) -> f32 {
    ((tick_count - MARGIN_DELAY) as f32 / MARGIN_TICKS).java_clamp(0.0, MAX_MARGIN)
}

pub fn clip_including_border(level: &Level, from: [f64; 3], to: [f64; 3], context: &CollisionContext) -> BlockHitResult {
    let hit = level.clip_colliders_for(from, to, context);
    let within = |[x, _, z]: [f64; 3]| within_bounds(&level.border, x, z);
    if !within(from) || within(hit.location) {
        return hit;
    }
    let ([min_x, max_x], [min_z, max_z]) = level.border.edges();
    let [dx, dy, dz] = [0, 1, 2].map(|axis| hit.location[axis] - from[axis]);
    let direction = approximate_nearest([dx, dy, dz]);
    let [x, y, z] = hit.location;
    let clamped = [x.java_clamp(min_x, max_x - BORDER_INSET), y, z.java_clamp(min_z, max_z - BORDER_INSET)];
    BlockHitResult::hit(clamped, direction, clamped.map(mth::floor), false).hit_border()
}

pub fn hit_on_move<A: Airspace>(
    airspace: &A,
    (position, delta): ([f64; 3], [f64; 3]),
    area: &Aabb,
    entity_margin: f32,
    context: &CollisionContext,
    can_hit: impl Fn(&Candidate<A::Target>) -> bool,
) -> Hit<A::Target> {
    let mut to = [0, 1, 2].map(|axis| position[axis] + delta[axis]);
    let block = clip_including_border(airspace.level(), position, to, context);
    if !block.miss {
        to = block.location;
    }
    let search = area.expand_towards(delta).inflate([SEARCH_REACH; 3]);
    match nearest_hit(airspace, (position, to), &search, entity_margin, can_hit) {
        Some(hit) => HitResult::Entity(EntityHitResult { entity: hit.struck, location: hit.location }),
        None => HitResult::of_block(block),
    }
}

pub fn nearest_hit<A: Airspace>(
    airspace: &A,
    (from, to): ([f64; 3], [f64; 3]),
    search: &Aabb,
    entity_margin: f32,
    can_hit: impl Fn(&Candidate<A::Target>) -> bool,
) -> Option<PathHit<A::Target>> {
    let inflate = f64::from(entity_margin);
    let mut nearest = f64::MAX;
    let mut found = None;
    for candidate in airspace.candidates(search) {
        if !can_hit(&candidate) {
            continue;
        }
        if let Some(location) = candidate.area.inflate([inflate; 3]).clip(from, to) {
            let distance = distance_squared(from, location);
            if distance < nearest {
                nearest = distance;
                found = Some(PathHit { struck: candidate.struck, location, position: candidate.position });
            }
        }
    }
    found
}

pub fn left_party<T>(party: Option<&Party<T>>, area: &Aabb, delta: [f64; 3]) -> bool {
    let Some(party) = party else {
        return true;
    };
    let reach = area.expand_towards(delta).inflate([SEARCH_REACH; 3]);
    !party.areas.iter().any(|member| reach.intersects(member))
}

pub fn lands<T>(hit: &Hit<T>, level: &Level) -> bool {
    match hit {
        HitResult::Miss(_) => false,
        HitResult::Entity(_) => true,
        HitResult::Block(block) => block.world_border || !level.block(block.pos).is_air(),
    }
}

pub struct PathHit<T> {
    pub struck: Struck<T>,
    pub location: [f64; 3],
    pub position: [f64; 3],
}

pub fn hits_on_path<A: Airspace>(
    airspace: &A,
    (from, to): ([f64; 3], [f64; 3]),
    search: &Aabb,
    entity_margin: f32,
    context: &CollisionContext,
    include_from: bool,
    can_hit: impl Fn(&Candidate<A::Target>) -> bool,
) -> Vec<PathHit<A::Target>> {
    let mut hits = Vec::new();
    for candidate in airspace.candidates(search) {
        if !can_hit(&candidate) {
            continue;
        }
        let location = match candidate.area.clip(from, to) {
            _ if include_from && candidate.area.contains(from) => Some(from),
            Some(exact) => Some(exact),
            None if entity_margin > 0.0 => outside_hit(airspace.level(), &candidate.area, (from, to), entity_margin, context),
            None => None,
        };
        if let Some(location) = location {
            hits.push(PathHit { struck: candidate.struck, location, position: candidate.position });
        }
    }
    hits
}

fn outside_hit(level: &Level, area: &Aabb, (from, to): ([f64; 3], [f64; 3]), entity_margin: f32, context: &CollisionContext) -> Option<[f64; 3]> {
    let outside = area.inflate([f64::from(entity_margin); 3]).clip(from, to)?;
    let block = clip_including_border(level, outside, area.center(), context);
    let towards = if block.miss { area.center() } else { block.location };
    area.clip(outside, towards).map(|_| outside)
}
