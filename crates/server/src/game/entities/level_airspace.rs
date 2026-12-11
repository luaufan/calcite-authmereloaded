use calcite_data::entity_type_id;

use super::Entities;
use super::arrow::Anchor;
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::mob::dead_or_dying;
use super::projectile::{self, Airspace, Candidate, Party, Struck};
use super::tick::Effect;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::{Level, World};

const PLAYER: &str = "minecraft:player";

pub struct PlayerMark {
    pub connection: ConnectionId,
    pub eye: [f64; 3],
    pub entity_id: i32,
    pub position: [f64; 3],
    pub hands: [u32; 2],
    pub uuid: u128,
    pub area: Aabb,
    pub alive: bool,
    pub spectator: bool,
    pub carrier: projectile::rocket::Carrier,
    pub team: Option<(String, bool)>,
    pub vehicle: Option<i32>,
}

pub struct LevelAirspace<'a> {
    level: &'a Level,
    store: &'a Entities,
    players: &'a [PlayerMark],
    items: bool,
    interactions: bool,
    world: Option<(&'a World, usize)>,
}

pub fn lance_airspace<'a>(level: &'a Level, store: &'a Entities, players: &'a [PlayerMark]) -> LevelAirspace<'a> {
    LevelAirspace { level, store, players, items: false, interactions: true, world: None }
}

pub fn arrow_flight_airspace<'a>((world, level): (&'a World, usize), store: &'a Entities, players: &'a [PlayerMark]) -> LevelAirspace<'a> {
    LevelAirspace { level: &world.levels[level], store, players, items: false, interactions: false, world: Some((world, level)) }
}

pub fn hook_airspace<'a>(level: &'a Level, store: &'a Entities, players: &'a [PlayerMark]) -> LevelAirspace<'a> {
    LevelAirspace { level, store, players, items: true, interactions: false, world: None }
}

fn pickable(entity: &Entity) -> bool {
    super::picking::pickable(entity)
}

fn hittable(entity: &Entity) -> bool {
    pickable(entity) && !matches!(entity.behavior, Behavior::Interaction(_))
}

pub(crate) fn alive(entity: &Entity) -> bool {
    !entity.removed && !matches!(entity.behavior, Behavior::Mob(_) if dead_or_dying(entity))
}

impl Entities {
    pub(super) fn self_and_passengers(&self, id: i32, out: &mut Vec<i32>) {
        out.push(id);
        if let Some(entity) = self.get(id) {
            for passenger in &entity.passengers {
                self.self_and_passengers(*passenger, out);
            }
        }
    }
}

impl LevelAirspace<'_> {
    fn mark(&self, connection: ConnectionId) -> Option<&PlayerMark> {
        self.players.iter().find(|mark| mark.connection == connection)
    }

    pub fn anchor(&self, owner: u128) -> Option<Anchor> {
        if let Some(mark) = self.players.iter().find(|mark| mark.uuid == owner) {
            let width = (mark.area.max[0] - mark.area.min[0]) as f32;
            return Some(Anchor { eye: mark.eye, width, player: true, acceptable: mark.alive && !mark.spectator });
        }
        let entity = self.store.get(self.store.entity_with_uuid(owner)?)?;
        let size = entity.size();
        let [x, y, z] = entity.body.position;
        let eye = [x, y + f64::from(size.eye_height), z];
        Some(Anchor { eye, width: size.width, player: false, acceptable: !entity.removed && !dead_or_dying(entity) })
    }

    pub(super) fn mob(&self, owner: u128) -> bool {
        self.store.entity_with_uuid(owner).and_then(|id| self.store.get(id)).is_some_and(|entity| matches!(entity.behavior, Behavior::Mob(_)))
    }

    pub(super) fn living(&self, owner: u128) -> bool {
        self.players.iter().any(|mark| mark.uuid == owner) || self.mob(owner)
    }

    pub fn party(&self, owner: u128) -> Option<Party<Member>> {
        let member = match self.players.iter().find(|mark| mark.uuid == owner) {
            Some(mark) => Member::Player(mark.connection),
            None => Member::Entity(self.store.entity_with_uuid(owner)?),
        };
        Some(self.party_of(member))
    }

    pub fn party_of(&self, owner: Member) -> Party<Member> {
        let root = self.root_of(owner);
        let mut members = Vec::new();
        self.self_and_passengers(root, &mut members);
        let areas = members.into_iter().filter_map(|member| self.area_of(member)).collect();
        Party { root, areas }
    }

    fn root_of(&self, member: Member) -> Member {
        let vehicle = match member {
            Member::Player(connection) => self.mark(connection).and_then(|mark| mark.vehicle),
            Member::Entity(id) => self.store.get(id).and_then(|entity| entity.vehicle),
        };
        match vehicle.and_then(|vehicle| self.store.member(vehicle)) {
            Some(vehicle) => self.root_of(vehicle),
            None => member,
        }
    }

    fn self_and_passengers(&self, member: Member, out: &mut Vec<Member>) {
        out.push(member);
        let Member::Entity(id) = member else {
            return;
        };
        for passenger in self.store.get(id).map(|entity| entity.passengers.as_slice()).unwrap_or_default() {
            if let Some(passenger) = self.store.member(*passenger) {
                self.self_and_passengers(passenger, out);
            }
        }
    }

    fn area_of(&self, member: Member) -> Option<Aabb> {
        match member {
            Member::Player(connection) => self.mark(connection).map(|mark| mark.area),
            Member::Entity(id) => self.store.get(id).map(Entity::bounding_box),
        }
    }
}

impl Airspace for LevelAirspace<'_> {
    type Target = Member;

    fn level(&self) -> &Level {
        self.level
    }

    fn candidates(&self, area: &Aabb) -> Vec<Candidate<Member>> {
        let player = entity_type_id(PLAYER).expect("vanilla has players");
        let mut found = Vec::new();
        for member in self.store.members_near(area) {
            let candidate = match member {
                Member::Player(connection) => self
                    .mark(connection)
                    .filter(|mark| mark.alive && !mark.spectator && mark.area.intersects(area))
                    .map(|mark| Candidate { struck: Struck { target: member, kind: player }, area: mark.area, position: mark.position, root: self.root_of(member), no_physics: false }),
                Member::Entity(id) => self
                    .store
                    .get(id)
                    .filter(|entity| alive(entity) && (hittable(entity) || self.items && matches!(entity.behavior, Behavior::Item(_)) || self.interactions && matches!(entity.behavior, Behavior::Interaction(_))))
                    .map(|entity| (entity.kind, entity.bounding_box(), entity.body.position, entity.no_physics))
                    .filter(|(_, entity_area, _, _)| entity_area.intersects(area))
                    .map(|(kind, entity_area, position, no_physics)| Candidate {
                        struck: Struck { target: member, kind },
                        area: entity_area,
                        position,
                        root: self.root_of(member),
                        no_physics,
                    }),
            };
            found.extend(candidate);
        }
        for part in self.store.parts_in(area, None).into_iter().filter(|part| !part.removed) {
            let Some(kind) = self.store.get(part.owner).map(|dragon| dragon.kind) else {
                continue;
            };
            let member = Member::Entity(part.id);
            found.push(Candidate { struck: Struck { target: member, kind }, area: part.area, position: part.position, root: self.root_of(Member::Entity(part.owner)), no_physics: false });
        }
        found
    }

    fn redirect(&self, hit: &projectile::Hit<Member>, owner: Option<u128>) -> Option<Effect> {
        projectile::redirected_entity(hit).map(|target| Effect::Redirect(target, owner))
    }

    fn world(&self) -> Option<(&World, usize)> {
        self.world
    }

    fn spares(&self, owner: Member, target: Member) -> bool {
        let (Member::Player(owner), Member::Player(target), Some((world, _))) = (owner, target, self.world) else {
            return false;
        };
        let (Some(owner), Some(target)) = (self.mark(owner), self.mark(target)) else {
            return false;
        };
        !world.player_can_harm_player(owner.uuid, target.uuid)
    }
}
