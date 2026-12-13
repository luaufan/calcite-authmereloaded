use calcite_data::attribute_ids::ENTITY_INTERACTION_RANGE;
use calcite_physics::CollisionContext;

use super::Game;
use super::entities::mob;
use super::entities::projectile::{Candidate, clip_including_border, hits_on_path};
use super::entities::{Behavior, Member, lance_airspace};
use super::play::AttackRange;
use super::play::body::view_vector;
use crate::physics::Aabb;

const SEARCH_REACH: f64 = 1.0;

pub(super) struct Lance {
    pub level: usize,
    pub jabber: Member,
    eye: [f64; 3],
    head_look: [f64; 3],
    reach: (f32, f32),
    margin: f32,
    along: f64,
    context: CollisionContext,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Game {
    pub(super) fn player_lance(&self, origin: crate::messages::ConnectionId, weapon: &calcite_items::ItemStack) -> Option<Lance> {
        let player = self.player(origin)?;
        let range = player.attack_range(weapon);
        let [y_rot, x_rot] = player.rotation();
        let head_look = view_vector(x_rot, y_rot);
        Some(Lance {
            level: player.level_index(),
            jabber: Member::Player(origin),
            eye: player.eye_position(&self.shared, true),
            head_look,
            reach: player.reach(&range),
            margin: range.hitbox_margin,
            along: dot(player.known_movement(), head_look),
            context: player.collision_context(),
        })
    }

    pub(super) fn mob_lance(&self, level: usize, id: i32, weapon: &calcite_items::ItemStack) -> Option<Lance> {
        let entity = self.entities[level].get(id)?;
        let living = &mob::state(entity)?.living;
        let range = AttackRange::of(weapon).unwrap_or_else(|| AttackRange::of_reach(living.attributes.value(ENTITY_INTERACTION_RANGE) as f32));
        let head_look = view_vector(entity.body.rotation[1], entity.body.head);
        let [x, y, z] = entity.body.position;
        Some(Lance {
            level,
            jabber: Member::Entity(id),
            eye: [x, y + f64::from(entity.size().eye_height), z],
            head_look,
            reach: range.mob_reach(),
            margin: range.hitbox_margin,
            along: dot(self.entity_known_movement(level, id), head_look),
            context: entity.collision_context(),
        })
    }

    fn entity_known_movement(&self, level: usize, id: i32) -> [f64; 3] {
        let Some(entity) = self.entities[level].get(id) else {
            return [0.0; 3];
        };
        match self.player_controller(level, id) {
            Some(connection) if !entity.removed => self.player(connection).map_or([0.0; 3], |player| player.known_movement()),
            _ => entity.body.delta,
        }
    }

    pub(super) fn player_controller(&self, level: usize, id: i32) -> Option<crate::messages::ConnectionId> {
        let store = &self.entities[level];
        store
            .get(id)?
            .passengers
            .iter()
            .filter_map(|&passenger| store.player_connection(passenger))
            .find(|&connection| self.player(connection).is_some_and(|player| player.controlled_vehicle(store) == Some(id)))
    }

    fn graph_root(&self, level: usize, member: Member) -> Member {
        let store = &self.entities[level];
        let member = match member {
            Member::Entity(id) => Member::Entity(store.part_owner(id).unwrap_or(id)),
            player => player,
        };
        let vehicle = match member {
            Member::Player(connection) => self.player(connection).and_then(|player| player.vehicle()),
            Member::Entity(id) => store.get(id).and_then(|entity| entity.vehicle),
        };
        vehicle.map_or(member, |vehicle| Member::Entity(store.root_vehicle(vehicle)))
    }

    fn piercable_player(&self, lance: &Lance, target: crate::messages::ConnectionId) -> bool {
        match lance.jabber {
            Member::Player(origin) => origin != target && self.jabbable(origin, target),
            Member::Entity(_) => self.player(target).is_some_and(|victim| !victim.is_invulnerable() && victim.is_alive() && !victim.is_spectator()),
        }
    }

    pub(super) fn lance_targets(&self, lance: &Lance) -> Vec<Member> {
        let level = lance.level;
        let (min, max) = lance.reach;
        let eye = lance.eye;
        let look = lance.head_look;
        let from = [0, 1, 2].map(|axis| eye[axis] + look[axis] * f64::from(min));
        let mut to = [0, 1, 2].map(|axis| eye[axis] + look[axis] * (f64::from(max) + lance.along.max(0.0)));
        let world = &self.shared.world.levels[level];
        let block = clip_including_border(world, eye, to, &lance.context);
        if !block.miss {
            to = block.location;
            let squared = |point: [f64; 3]| (0..3).map(|axis| (point[axis] - eye[axis]).powi(2)).sum::<f64>();
            if squared(to) < squared(from) {
                return Vec::new();
            }
        }
        let half = f64::from(lance.margin) / 2.0;
        let start = Aabb::new(from.map(|axis| axis - half), from.map(|axis| axis + half));
        let search = start.expand_towards([0, 1, 2].map(|axis| to[axis] - from[axis])).inflate([SEARCH_REACH; 3]);
        let marks = self.player_marks(level);
        let airspace = lance_airspace(world, &self.entities[level], &marks);
        let root = self.graph_root(level, lance.jabber);
        let can_hit = |candidate: &Candidate<Member>| {
            let target = candidate.struck.target;
            target != lance.jabber
                && match target {
                    Member::Entity(id) => {
                        let store = &self.entities[level];
                        match store.get(id) {
                            Some(entity) if matches!(entity.behavior, Behavior::Interaction(_)) => !mob::invulnerable_to_piercing_weapon(entity),
                            Some(entity) => !mob::invulnerable_to_piercing_weapon(entity) && self.graph_root(level, target) != root,
                            None => store.part_owner(id).is_some() && self.graph_root(level, target) != root,
                        }
                    }
                    Member::Player(connection) => self.piercable_player(lance, connection) && self.graph_root(level, target) != root,
                }
        };
        hits_on_path(&airspace, (from, to), &search, lance.margin, &lance.context, true, can_hit).into_iter().map(|hit| hit.struck.target).collect()
    }
}
