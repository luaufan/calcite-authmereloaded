use calcite_math::JavaFloat;
use calcite_java::double_to_string;
use calcite_java::mth::wrap_degrees;
use calcite_physics::CollisionContext;
use calcite_protocol::play::{self, MoveVehicle};
use calcite_protocol::plain_text;

use super::entities::{Effect, Entity, boat, mob};
use super::play::PlayListener;
use super::play::body::Place;
use super::{Game, Listener, send};
use crate::log;
use crate::messages::ConnectionId;
use crate::physics::{collides_with_anything_new, length_squared, no_collision_for, no_entity_collision, only_air};
use crate::world::World;

const Y: usize = 1;
const MAX_HORIZONTAL: f64 = 3.0e7;
const MAX_VERTICAL: f64 = 2.0e7;
const TOO_FAST: f64 = 100.0;
const WRONG_MOVEMENT: f64 = 0.0625;
const FLOATING_DROP: f64 = -0.031_25;
const FLOATING_REACH: f64 = 0.0625;
const FLOATING_DEPTH: f64 = -0.55;
const KNOWN_MOVEMENT: f32 = 1.0e-5;

struct Steer<'a> {
    world: &'a World,
    level: usize,
    rider: &'a str,
    owner: bool,
    allow_flight: bool,
    first_good: [f64; 3],
    last_good: [f64; 3],
}

enum Steered {
    Reset,
    Moved { delta: [f64; 3], floating: bool },
}

impl Game {
    fn vehicle_movement(&self, player: &PlayListener) -> Option<[f64; 3]> {
        let store = &self.entities[player.level_index()];
        player.uncontrolled_vehicle(store).and_then(|(vehicle, controller)| {
            let driver = controller.and_then(|entity| store.player_connection(entity)).and_then(|connection| self.player(connection));
            match driver {
                Some(driver) => Some(driver.own_known_movement()),
                None => store.get(vehicle).map(super::entities::minecart::known_movement),
            }
        })
    }

    pub(in crate::game) fn live_known_movement(&self, player: &PlayListener) -> [f64; 3] {
        self.vehicle_movement(player).unwrap_or_else(|| player.own_known_movement())
    }

    pub(super) fn sync_vehicle_movement(&mut self, origin: ConnectionId) {
        let Some(movement) = self.player(origin).map(|player| self.vehicle_movement(player)) else {
            return;
        };
        if let Some(player) = self.player_mut(origin) {
            player.set_vehicle_movement(movement);
        }
    }

    pub(super) fn sync_vehicle_movements(&mut self) {
        for id in self.joined.clone() {
            self.sync_vehicle_movement(id);
        }
    }

    pub(super) fn controlled_vehicle(&self, origin: ConnectionId) -> Option<(usize, i32)> {
        let player = self.player(origin)?;
        let level = player.level_index();
        player.controlled_vehicle(&self.entities[level]).map(|vehicle| (level, vehicle))
    }

    fn reset_uncontrolled_vehicle(&mut self, origin: ConnectionId, request: &MoveVehicle) {
        let Some(peer) = self.peers.get_mut(&origin) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        let level = player.level_index();
        if let Some(packet) = player.reset_uncontrolled_vehicle(&self.entities[level], request) {
            send(&peer.commands, packet);
        }
    }

    pub(super) fn move_vehicle(&mut self, origin: ConnectionId, request: &MoveVehicle, now: u64) {
        let Some((level, vehicle)) = self.controlled_vehicle(origin) else {
            self.reset_uncontrolled_vehicle(origin, request);
            return;
        };
        let Some(player) = self.player(origin).filter(|player| player.watched_vehicle() == Some(vehicle)) else {
            return;
        };
        let (first_good, last_good) = player.vehicle_goods();
        let rider = player.profile.name.clone();
        let owner = self.shared.players.is_owner(player.profile.id);
        let colliders = self.steered_colliders(level, vehicle, request.position);
        let Some(mut entity) = self.entities[level].take(vehicle) else {
            return;
        };
        entity.body.colliders = colliders;
        let steer = Steer { world: &self.shared.world, level, rider: &rider, owner, allow_flight: self.shared.properties.allow_flight, first_good, last_good };
        let mut effects = Vec::new();
        let steered = steer.apply(&mut entity, request, &mut effects);
        if mob::state(&entity).is_some() {
            effects.extend(mob::motion_effects(&mut entity));
        }
        let (position, rotation) = (entity.body.position, entity.body.rotation);
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, vehicle, position, effects);
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            match steered {
                Steered::Reset => send(&peer.commands, play::vehicle_position(position, rotation)),
                Steered::Moved { delta, floating } => {
                    player.vehicle_moved(position, (delta, floating), length_squared(delta) > f64::from(KNOWN_MOVEMENT), now);
                }
            }
        }
        if matches!(steered, Steered::Moved { .. }) {
            self.player_moved(origin, [0.0; 3], &mut others);
            self.broadcast_from(origin, &others);
        }
    }
}

impl Steer<'_> {
    fn apply(&self, vehicle: &mut Entity, request: &MoveVehicle, effects: &mut Vec<Effect>) -> Steered {
        let start = vehicle.body.position;
        let [x, y, z] = request.position;
        let target = [x.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL), y.java_clamp(-MAX_VERTICAL, MAX_VERTICAL), z.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL)];
        let rotation = request.rotation.map(wrap_degrees);
        let from_first = difference(target, self.first_good);
        if length_squared(from_first) - length_squared(vehicle.body.delta) > TOO_FAST && !self.owner {
            let [dx, dy, dz] = from_first.map(double_to_string);
            log::warn(&format!("{} (vehicle of {}) moved too quickly! {dx},{dy},{dz}", name(vehicle), self.rider));
            return Steered::Reset;
        }
        let size = vehicle.size();
        let place = Place { world: self.world, level: self.level, size };
        let old_area = vehicle.body.area(size);
        let step = difference(target, self.last_good);
        let rests = vehicle.body.vertical_collision_below;
        let physique = match boat::state(vehicle) {
            Some(_) => boat::physique(vehicle).remote(),
            None => mob::physique(vehicle).remote(),
        };
        if mob::state(vehicle).is_some() && vehicle.body.on_climbable(&place, &physique) {
            vehicle.body.reset_fall();
        }
        vehicle.body.move_by(&place, &physique, step);
        let mut miss = difference(target, vehicle.body.position);
        miss[Y] = 0.0;
        let fail = length_squared(miss) > WRONG_MOVEMENT;
        if fail {
            log::warn(&format!("{} (vehicle of {}) moved wrongly! {}", name(vehicle), self.rider, double_to_string(length_squared(miss).sqrt())));
        }
        let context = vehicle.body.collision_context(&physique);
        let blocked = fail && no_collision_for(self.world, self.level, old_area, &context) && no_entity_collision(&old_area, &vehicle.body.colliders);
        let new_area = vehicle.bounding_box().moved(difference(target, vehicle.body.position));
        let pre_move = vehicle.body.pre_move_context(&physique, old_area.min[Y]);
        if blocked || collides_with_anything_new(self.world, self.level, &vehicle.body.colliders, (&old_area, &new_area), &pre_move) {
            vehicle.body.snap_to(start, rotation);
            vehicle.body.remove_latest_movement();
            return Steered::Reset;
        }
        vehicle.body.snap_to(target, rotation);
        let delta = difference(vehicle.body.position, start);
        let horizontal = vehicle.body.collisions()[0];
        let context = vehicle.body.collision_context(&physique);
        vehicle.body.set_on_ground_with_movement(&place, &context, request.on_ground, horizontal, delta);
        if boat::state(vehicle).is_some() {
            boat::steered_fall(vehicle, &place, &context, delta, request.on_ground);
        } else {
            self.land_steered_mob(vehicle, &place, &context, (delta, request.on_ground), effects);
        }
        let floating = step[Y] >= FLOATING_DROP
            && !rests
            && !self.allow_flight
            && !mob::happy_ghast_flying_vehicle(vehicle)
            && !vehicle.no_gravity()
            && only_air(self.world, self.level, &vehicle.body.area(size).inflate([FLOATING_REACH; 3]).expand_towards([0.0, FLOATING_DEPTH, 0.0]));
        Steered::Moved { delta, floating }
    }

    fn land_steered_mob(&self, vehicle: &mut Entity, place: &Place, context: &CollisionContext, (delta, on_ground): ([f64; 3], bool), effects: &mut Vec<Effect>) {
        let multiplier = vehicle.wetness.contact.fall_distance_multiplier();
        let landing = vehicle.body.check_fall(place, context, delta, on_ground, multiplier);
        if let Some(landing) = landing.filter(|_| !mob::is_happy_ghast(vehicle)) {
            match mob::state(vehicle) {
                Some(_) => mob::land(vehicle, &landing, &mob::Place { world: self.world, level: self.level, store: None }, effects),
                None => vehicle.body.reset_fall(),
            }
        }
    }
}

fn name(entity: &Entity) -> String {
    plain_text(&entity.display_name(None))
}

fn difference(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|axis| first[axis] - second[axis])
}
