use calcite_math::JavaFloat;
use calcite_loot::EntityFacts;
use calcite_java::mth::wrap_degrees;

use super::Game;
use super::commands::Target;
use super::entities::Member;
use super::play::body::view_vector;
use crate::messages::ConnectionId;
use crate::physics::Aabb;

const LOOKING_AT_RANGE: f64 = 100.0;
const SEARCH_MARGIN: f64 = 1.0;
const SIGHT_RANGE: f64 = 128.0;

fn turned_pitch(x_rot: f32) -> f32 {
    if x_rot.is_finite() { (wrap_degrees(x_rot) % 360.0).java_clamp(-90.0, 90.0) } else { x_rot }
}

fn distance_squared(from: [f64; 3], to: [f64; 3]) -> f64 {
    (0..3).map(|axis| (to[axis] - from[axis]) * (to[axis] - from[axis])).sum()
}

impl Game {
    pub(super) fn looking_at_facts(&self, id: ConnectionId, turned: Option<[f32; 2]>) -> Option<Box<EntityFacts>> {
        let seen = self.looked_at(id, turned)?;
        if !self.player_sees(id, seen) {
            return None;
        }
        self.facts_to_depth(seen, calcite_loot::loot_reads().relation_depth.saturating_sub(1)).map(Box::new)
    }

    fn looked_at(&self, id: ConnectionId, turned: Option<[f32; 2]>) -> Option<Target> {
        let player = self.player(id)?;
        let level = player.level_index();
        let from = player.eye_position(&self.shared, true);
        let x_rot = turned.map_or_else(|| player.rotation()[1], |[_, x_rot]| turned_pitch(x_rot));
        let view = view_vector(x_rot, player.head_yaw());
        let to: [f64; 3] = std::array::from_fn(|axis| from[axis] + view[axis] * LOOKING_AT_RANGE);
        let search = Aabb::new(from, to).inflate([SEARCH_MARGIN; 3]);
        let mut nearest = None;
        let mut nearest_distance = f64::MAX;
        for member in self.entities[level].members_near(&search) {
            let Some(area) = self.hit_area(level, member, id).filter(|area| area.intersects(&search)) else {
                continue;
            };
            let Some(location) = area.clip(from, to) else {
                continue;
            };
            let distance = distance_squared(from, location);
            if distance < nearest_distance {
                nearest = Some(Target::of(level, member));
                nearest_distance = distance;
            }
        }
        nearest
    }

    fn hit_area(&self, level: usize, member: Member, looker: ConnectionId) -> Option<Aabb> {
        match member {
            Member::Player(id) if id == looker => None,
            Member::Player(id) => self.player(id).filter(|other| !other.is_spectator()).map(|other| other.bounding_box(&self.shared)),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| entity.bounding_box()),
        }
    }

    fn player_sees(&self, id: ConnectionId, seen: Target) -> bool {
        let Some(player) = self.player(id) else {
            return false;
        };
        let Some(to) = self.eye_of(seen) else {
            return false;
        };
        let from = player.eye_position(&self.shared, true);
        let level = &self.shared.world.levels[player.level_index()];
        distance_squared(from, to).sqrt() <= SIGHT_RANGE && level.chunk_reads.muted(|| level.clip_colliders_for(from, to, &player.collision_context()).miss)
    }

    pub(in crate::game) fn eye_of(&self, target: Target) -> Option<[f64; 3]> {
        match target {
            Target::Player(id) => self.player(id).map(|player| player.eye_position(&self.shared, true)),
            Target::Entity(level, id) => self.entities[level].get(id).map(|entity| {
                let [x, y, z] = entity.body.position;
                [x, y + f64::from(entity.size().eye_height), z]
            }),
        }
    }
}
