use calcite_java::mth;

use calcite_data::{entity_is, entity_type_id, entity_types, tags};

use super::Entities;
use super::boat::{BoatSeat, Rider};
use super::entity::{Behavior, Entity};
use crate::game::tracking::Riding;

const BOARDING_COOLDOWN: i32 = 60;
const ANIMAL: &str = "Animal";
const PLAYER: &str = "minecraft:player";
const ENTITY_TAGS: &str = "minecraft:entity_type";
const CAN_TURN_IN_BOATS: &str = "minecraft:can_turn_in_boats";
const REFUSING_PASSENGERS: [&str; 2] = ["minecraft:marker", "minecraft:ominous_item_spawner"];
const CAMEL_PASSENGER_LIMIT: usize = 2;
const RIDER_TURNING_CARRIERS: [&str; 2] = ["Chicken", "AbstractHorse"];
const LOWERED_CART_RIDERS: [&str; 2] = ["Villager", "WanderingTrader"];
const LOWERED_CART_SEAT: [f64; 3] = [0.0; 3];

pub fn can_add_passenger(carrier: &Entity) -> bool {
    if matches!(carrier.behavior, Behavior::Marker) {
        return false;
    }
    if super::mob::nether::is_strider(carrier) {
        return super::mob::nether::accepts_passenger(carrier);
    }
    match super::boat::state(carrier) {
        Some(boat) => carrier.passengers.len() < boat.max_passengers() && !carrier.eye_in_water(),
        None if super::mob::equine::equine(carrier).is_some_and(|equine| equine.breed.camel()) => carrier.passengers.len() <= CAMEL_PASSENGER_LIMIT,
        None if super::mob::is_happy_ghast(carrier) => carrier.passengers.len() < super::mob::HAPPY_GHAST_PASSENGERS,
        None => carrier.passengers.is_empty(),
    }
}

pub fn can_ride(rider: &Entity) -> bool {
    rider.boarding_cooldown <= 0 && !super::mob::is_warden(rider) && !super::mob::is_wither(rider) && !super::mob::dragon::is_dragon(rider)
}

pub fn could_accept_passenger(carrier: &Entity) -> bool {
    !REFUSING_PASSENGERS.contains(&carrier.definition().name)
}

pub fn mount(rider: &mut Entity, vehicle: &mut Entity) {
    rider.data.set_standing();
    super::mob::shulker_started_riding(rider);
    rider.vehicle = Some(vehicle.id);
    vehicle.passengers.push(rider.id);
    if let Some(rotation) = super::mob::equine::mount_snap(vehicle) {
        rider.body.snap_rotation(rotation);
        if let Behavior::Mob(mob) = &mut rider.behavior {
            [mob.living.y_rot_o, mob.living.x_rot_o] = rider.body.rotation;
        }
    }
}

impl Entities {
    pub fn start_riding(&mut self, rider: i32, vehicle: i32) {
        if self.limb(rider).is_some() {
            self.seat_limb(rider, vehicle);
            return;
        }
        let Some(mut entity) = self.take(rider) else {
            return;
        };
        if let Some(carrier) = self.member_or_limb_mut(vehicle) {
            mount(&mut entity, carrier);
        }
        self.restore(entity);
    }

    pub fn board(&mut self, rider: i32, vehicle: i32) {
        let first_is_player = self.member_or_limb(vehicle).and_then(|carrier| carrier.passengers.first()).is_some_and(|first| self.has_player(*first));
        let Some(carrier) = self.member_or_limb_mut(vehicle) else {
            return;
        };
        if carrier.passengers.is_empty() || first_is_player {
            carrier.passengers.push(rider);
        } else {
            carrier.passengers.insert(0, rider);
        }
    }

    pub fn alight(&mut self, rider: i32, vehicle: i32) {
        if let Some(carrier) = self.member_or_limb_mut(vehicle) {
            carrier.passengers.retain(|passenger| *passenger != rider);
        }
    }

    pub fn forget_rider(&mut self, rider: i32) {
        let reaches = &self.reaches;
        for carrier in self.members.values_mut().map(|entity| reaches.lent(entity)) {
            carrier.passengers.retain(|passenger| *passenger != rider);
        }
        self.forget_limb_rider(rider);
    }

    pub fn root_vehicle(&self, vehicle: i32) -> i32 {
        let mut root = vehicle;
        while let Some(next) = self.get(root).and_then(|entity| entity.vehicle) {
            root = next;
        }
        root
    }

    pub fn carrier(&self, vehicle: i32) -> Option<(i32, Vec<i32>)> {
        self.member_or_limb(vehicle).map(|carrier| (carrier.id, carrier.passengers.clone()))
    }

    pub fn carries(&self, vehicle: i32, rider: i32) -> bool {
        self.member_or_limb(vehicle).is_some_and(|carrier| !carrier.removed && carrier.passengers.contains(&rider))
    }

    pub fn stop_riding(&mut self, rider: i32) {
        let Some(vehicle) = self.member_or_limb_mut(rider).and_then(|rider| rider.vehicle.take()) else {
            return;
        };
        if let Some(rider) = self.member_or_limb_mut(rider) {
            rider.boarding_cooldown = BOARDING_COOLDOWN;
        }
        if let Some(vehicle) = self.member_or_limb_mut(vehicle) {
            vehicle.passengers.retain(|passenger| *passenger != rider);
        }
    }

    pub fn riding(&self, id: i32) -> Riding {
        self.get(id).map_or_else(Riding::default, |entity| self.riding_for(entity))
    }

    pub fn riding_for(&self, entity: &Entity) -> Riding {
        let vehicle = entity.vehicle.and_then(|vehicle| self.carrier(vehicle));
        Riding {
            passengers: entity.passengers.clone(),
            vehicle,
            leash_holder: entity.leash.and_then(|leash| leash.holder()),
        }
    }

    pub fn widest_passenger_range(&self, id: i32) -> i32 {
        let Some(carrier) = self.member_or_limb(id) else {
            return 0;
        };
        carrier.passengers.iter().map(|&passenger| self.passenger_range(passenger)).max().unwrap_or(0)
    }

    fn passenger_range(&self, passenger: i32) -> i32 {
        match self.get(passenger) {
            Some(rider) => rider.definition().tracking_range.max(self.widest_passenger_range(passenger)),
            None if self.has_player(passenger) => entity_type_id(PLAYER).map_or(0, |kind| entity_types()[kind].tracking_range),
            None => 0,
        }
    }

    pub fn player_passengers(&self, id: i32) -> usize {
        self.player_riders(self.get(id).map_or(&[][..], |entity| &entity.passengers[..]))
    }

    pub fn player_riders(&self, passengers: &[i32]) -> usize {
        passengers.iter().map(|&passenger| usize::from(self.has_player(passenger)) + self.player_passengers(passenger)).sum()
    }

    pub fn rides(&self, rider: i32) -> bool {
        self.get(rider).and_then(|rider| rider.vehicle).is_some_and(|vehicle| self.carries(vehicle, rider))
    }

    pub fn rider_position(&self, vehicle: i32, rider: i32, hold: [f64; 3], game_time: i64) -> Option<[f64; 3]> {
        let carrier = self.member_or_limb(vehicle)?;
        let index = carrier.passengers.iter().position(|passenger| *passenger == rider)?;
        let seat = match super::boat::state(carrier) {
            Some(boat) => {
                let animal = self.get(rider).is_some_and(|passenger| entity_is(passenger.kind, ANIMAL));
                super::boat::seat(carrier, boat, BoatSeat { index, count: carrier.passengers.len(), animal })
            }
            None if super::minecart::state(carrier).is_some() && self.get(rider).is_some_and(|passenger| LOWERED_CART_RIDERS.iter().any(|class| entity_is(passenger.kind, class))) => LOWERED_CART_SEAT,
            None if super::mob::equine::equine(carrier).is_some_and(|equine| equine.breed.camel()) => {
                let animal = self.get(rider).is_some_and(|passenger| entity_is(passenger.kind, ANIMAL));
                super::mob::equine::camel_seat(carrier, &super::mob::equine::CamelSeat { index, animal }, game_time)?
            }
            None if matches!(carrier.behavior, Behavior::Limb(_)) => [0.0, f64::from(carrier.size().height), 0.0],
            None if super::mob::is_cube(carrier) => super::mob::cube_seat(carrier)?,
            None => {
                let definition = carrier.definition();
                let point = match super::mob::state(carrier) {
                    Some(mob) => mob.riding_seat(definition, &carrier.data, index),
                    None => definition.passengers[index.min(definition.passengers.len() - 1)],
                };
                let seat = turned(point, carrier.body.rotation[0]);
                match super::mob::equine::rider_offset(carrier) {
                    Some(offset) => [0, 1, 2].map(|axis| seat[axis] + offset[axis]),
                    None => seat,
                }
            }
        };
        let base = carrier.body.position;
        Some([0, 1, 2].map(|axis| base[axis] + seat[axis] - hold[axis]))
    }

    pub fn position_rider(&mut self, vehicle: i32, rider: i32, game_time: i64) {
        let Some(passenger) = self.get(rider) else {
            return;
        };
        let adult = passenger.definition().vehicle[0];
        let width = passenger.size().width;
        let narrow = self.member_or_limb(vehicle).is_some_and(|carrier| carrier.size().width <= width);
        let attachment = super::mob::state(passenger).map_or(adult, |mob| mob.vehicle_attachment(adult, narrow, &passenger.data));
        let hold = turned(attachment, passenger.body.rotation[0]);
        let Some(position) = self.rider_position(vehicle, rider, hold, game_time) else {
            return;
        };
        let Some(mut passenger) = self.take(rider) else {
            return;
        };
        passenger.body.set_position(position);
        if let Some(carrier) = self.get(vehicle) {
            turn_in_boat(carrier, &mut passenger);
            turn_with_carrier(carrier, &mut passenger);
        }
        self.restore(passenger);
    }

    pub fn boat_turn(&self, vehicle: i32, rider: i32, [y_rot, y_head_rot]: [f32; 2]) -> Option<f32> {
        let carrier = self.get(vehicle)?;
        let boat = super::boat::state(carrier)?;
        if turns_freely(entity_type_id(PLAYER)?) {
            return None;
        }
        let clamped = super::boat::clamp_rider(carrier, boat, &Rider { id: rider, animal: false, mob: false }, [y_rot, y_head_rot]);
        Some(clamped.y_rot)
    }
}

fn turns_freely(kind: usize) -> bool {
    tags().get(ENTITY_TAGS, CAN_TURN_IN_BOATS).is_some_and(|types| types.contains(&(kind as u32)))
}

fn turn_with_carrier(carrier: &Entity, passenger: &mut Entity) {
    if !RIDER_TURNING_CARRIERS.iter().any(|class| entity_is(carrier.kind, class)) {
        return;
    }
    let Some(body_rot) = super::mob::state(carrier).map(|mob| mob.living.y_body_rot) else {
        return;
    };
    if let Behavior::Mob(mob) = &mut passenger.behavior {
        mob.living.y_body_rot = body_rot;
    }
}

fn turn_in_boat(carrier: &Entity, passenger: &mut Entity) {
    let Some(boat) = super::boat::state(carrier) else {
        return;
    };
    if turns_freely(passenger.kind) {
        return;
    }
    let mob = matches!(&passenger.behavior, Behavior::Mob(mob) if mob.kind.is_mob());
    let rider = Rider { id: passenger.id, animal: entity_is(passenger.kind, ANIMAL), mob };
    let clamped = super::boat::clamp_rider(carrier, boat, &rider, [passenger.body.rotation[0], passenger.body.head]);
    if let Behavior::Mob(mob) = &mut passenger.behavior {
        mob.living.y_body_rot = clamped.y_body_rot;
    }
    passenger.body.rotation[0] = clamped.y_rot;
    if let Some(head) = clamped.y_head_rot {
        passenger.body.head = head;
    }
}

pub fn turned([x, y, z]: [f64; 3], y_rot: f32) -> [f64; 3] {
    let radians = f64::from(-y_rot * mth::DEG_TO_RAD);
    let cos = f64::from(mth::cos(radians));
    let sin = f64::from(mth::sin(radians));
    [x * cos + z * sin, y, z * cos - x * sin]
}
