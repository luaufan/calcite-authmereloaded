use super::Game;
use super::play::TeleportFacts;
use super::entities::kind_set::KindSet;
use super::entities::pushing::pushable;
use super::entities::{Entities, Entity, boat, minecart, mob};
use crate::messages::ConnectionId;
use crate::physics::{Aabb, no_entity_collision};

const SEARCH_MARGIN: f64 = 1.0;
const REACH_PER_DELTA: f64 = 2.0;

struct Collider {
    id: i32,
    root: i32,
    vehicle: bool,
}

impl Game {
    pub(super) fn entity_colliders(&self, level: usize, id: i32) -> Vec<Aabb> {
        let store = &self.entities[level];
        let Some(entity) = store.get(id) else {
            return Vec::new();
        };
        let reach = REACH_PER_DELTA * entity.body.delta.iter().fold(0.0_f64, |most, axis| most.max(axis.abs())) + SEARCH_MARGIN;
        let source = Collider { id, root: store.root_vehicle(id), vehicle: is_vehicle(entity) };
        self.colliders_in(level, &entity.bounding_box().inflate([reach; 3]), &source)
    }

    pub(super) fn steered_colliders(&self, level: usize, id: i32, target: [f64; 3]) -> Vec<Aabb> {
        let store = &self.entities[level];
        let Some(entity) = store.get(id) else {
            return Vec::new();
        };
        let source = Collider { id, root: store.root_vehicle(id), vehicle: is_vehicle(entity) };
        let area = entity.bounding_box();
        let moved = area.moved([0, 1, 2].map(|axis| target[axis] - entity.body.position[axis]));
        self.colliders_in(level, &area.minmax(&moved).inflate([SEARCH_MARGIN; 3]), &source)
    }

    pub(super) fn player_colliders(&self, connection: ConnectionId, target: Option<[f64; 3]>) -> Vec<Aabb> {
        let Some(player) = self.player(connection) else {
            return Vec::new();
        };
        let level = player.level_index();
        let store = &self.entities[level];
        let id = player.entity_id();
        let source = Collider { id, root: player.vehicle().map_or(id, |vehicle| store.root_vehicle(vehicle)), vehicle: false };
        let area = player.bounding_box(&self.shared);
        let offset = target.map_or(player.body().delta, |target| [0, 1, 2].map(|axis| target[axis] - player.position()[axis]));
        self.colliders_in(level, &area.minmax(&area.moved(offset)).inflate([SEARCH_MARGIN; 3]), &source)
    }

    pub(super) fn teleport_facts(&self, connection: ConnectionId) -> TeleportFacts {
        TeleportFacts { hard_colliders: self.teleport_colliders(connection), leaving: self.teleport_leaving(connection) }
    }

    pub(super) fn teleport_colliders(&self, connection: ConnectionId) -> Vec<Aabb> {
        let Some((player, diameter)) = self.player(connection).and_then(|player| Some((player, player.random_teleport_reach()?))) else {
            return Vec::new();
        };
        let level = player.level_index();
        let store = &self.entities[level];
        let area = player.bounding_box(&self.shared);
        let reach = f64::from(diameter) / 2.0 + SEARCH_MARGIN;
        let floor = f64::from(self.shared.world.levels[level].min_y());
        let search = Aabb::new([area.min[0] - reach, floor.min(area.min[1] - reach), area.min[2] - reach], area.max.map(|axis| axis + reach));
        store
            .search(&search)
            .into_iter()
            .filter_map(|other| store.get(other))
            .filter(|entity| can_be_collided_with(entity, None))
            .map(Entity::bounding_box)
            .collect()
    }

    fn colliders_in(&self, level: usize, area: &Aabb, source: &Collider) -> Vec<Aabb> {
        let store = &self.entities[level];
        let candidates = if source.vehicle { store.search_with_players(area) } else { store.search_kinds(area, hard_kinds()) };
        candidates
            .into_iter()
            .filter(|other| *other != source.id)
            .filter_map(|other| self.collider(level, other, source))
            .collect()
    }

    fn collider(&self, level: usize, other: i32, source: &Collider) -> Option<Aabb> {
        let store = &self.entities[level];
        if let Some(connection) = store.player_connection(other) {
            let player = self.player(connection)?;
            let other_root = player.vehicle().map_or(other, |carrier| store.root_vehicle(carrier));
            let collides = source.vehicle && !player.is_spectator() && player.pushable(&self.shared) && other_root != source.root;
            return collides.then(|| player.bounding_box(&self.shared));
        }
        let entity = store.get(other)?;
        let collides = can_be_collided_with(entity, store.get(source.id)) || source.vehicle && pushable(entity, &self.shared.world, level);
        (collides && store.root_vehicle(other) != source.root).then(|| entity.bounding_box())
    }
}

fn is_vehicle(entity: &Entity) -> bool {
    boat::state(entity).is_some() || minecart::state(entity).is_some()
}

pub(in crate::game) fn no_hard_collision(store: &Entities, area: &Aabb, root: Option<i32>) -> bool {
    let colliders: Vec<Aabb> = store
        .search(&area.inflate([SEARCH_MARGIN; 3]))
        .into_iter()
        .filter(|&other| root.is_none_or(|root| store.root_vehicle(other) != root))
        .filter_map(|other| store.get(other))
        .filter(|entity| can_be_collided_with(entity, None))
        .map(Entity::bounding_box)
        .collect();
    no_entity_collision(area, &colliders)
}

fn hard_kinds() -> KindSet {
    static HARD: std::sync::OnceLock<KindSet> = std::sync::OnceLock::new();
    *HARD.get_or_init(|| KindSet::of(may_be_collided_with))
}

fn may_be_collided_with(kind: usize) -> bool {
    let name = calcite_data::entity_types()[kind].name;
    boat::is_boat(kind) || name == mob::SHULKER || name == mob::HAPPY_GHAST
}

pub(in crate::game) fn can_be_collided_with(entity: &Entity, other: Option<&Entity>) -> bool {
    boat::state(entity).is_some() || super::entities::mob::shulker_collidable(entity) || super::entities::mob::happy_ghast_collidable(entity, other)
}
