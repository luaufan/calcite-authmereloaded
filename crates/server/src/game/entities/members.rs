use std::sync::OnceLock;

use calcite_data::entity_type_id;

use super::Entities;
use super::entity::Behavior;
use super::sections::{block_of, section_key};
use crate::game::{Game, Listener};
use crate::messages::ConnectionId;
use crate::physics::Aabb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Member {
    Player(ConnectionId),
    Entity(i32),
}

pub(super) struct Living {
    pub member: Member,
    pub position: [f64; 3],
    pub height: f64,
}

const PLAYER: &str = "minecraft:player";

pub fn player_kind() -> usize {
    static KIND: OnceLock<usize> = OnceLock::new();
    *KIND.get_or_init(|| entity_type_id(PLAYER).expect("the player is an entity type"))
}

#[derive(Clone, Copy)]
pub(super) struct Listed {
    pub(super) id: i32,
    pub(super) kind: u32,
    pub(super) slot: u32,
}

pub struct Passing<T> {
    pub kind: usize,
    pub wanted: T,
    pub position: [f64; 3],
    pub mob: bool,
}

pub struct Present {
    pub(super) connection: ConnectionId,
    section: i64,
}

impl Entities {
    pub fn add_player(&mut self, id: i32, connection: ConnectionId, position: [f64; 3]) {
        if self.players.contains_key(&id) {
            return;
        }
        let section = section_key(block_of(position));
        self.sections.insert(section, id, super::box_slots::NO_SLOT, player_kind());
        self.order.push(Listed { id, kind: player_kind() as u32, slot: super::box_slots::NO_SLOT });
        self.order_version += 1;
        self.tag_index.get_mut().appended((self.order_version - 1, self.order_version), id, None::<&Vec<String>>);
        self.player_order.push(id);
        self.start_ticking_always(id);
        self.players.insert(id, Present { connection, section });
    }

    pub fn players_in_order(&self) -> Vec<ConnectionId> {
        self.player_order.iter().filter_map(|id| self.player_connection(*id)).collect()
    }

    pub fn player_connection(&self, id: i32) -> Option<ConnectionId> {
        self.players.get(&id).map(|present| present.connection)
    }

    pub fn remove_player(&mut self, id: i32) {
        if let Some(present) = self.players.remove(&id) {
            self.sections.remove(present.section, id);
            self.order.retain(|listed| listed.id != id);
            self.order_version += 1;
            self.tag_index.get_mut().removed((self.order_version - 1, self.order_version), &[id]);
            self.player_order.retain(|member| *member != id);
            self.stop_ticking(id);
        }
    }

    pub fn move_player(&mut self, id: i32, position: [f64; 3]) {
        let section = section_key(block_of(position));
        let Some(present) = self.players.get_mut(&id) else {
            return;
        };
        if present.section != section {
            self.sections.remove(present.section, id);
            self.sections.insert(section, id, super::box_slots::NO_SLOT, player_kind());
            present.section = section;
        }
    }

    pub fn relocate(&mut self, id: i32) {
        let reaches = &self.reaches;
        let Some(entity) = self.members.get_mut(&id).map(|entity| reaches.lent(entity)) else {
            return;
        };
        let section = section_key(block_of(entity.body.position));
        if section != entity.section {
            self.sections.remove(entity.section, id);
            let group = self.sections.insert(section, id, entity.slot, entity.kind);
            self.reaches.join(entity.slot, group);
            let from = std::mem::replace(&mut entity.section, section);
            self.follow_section(id, from, section);
            self.listen(id);
        }
    }

    pub fn has_player(&self, id: i32) -> bool {
        self.players.contains_key(&id)
    }

    pub fn member_with_entity(&self, id: i32) -> Option<(Member, Option<&super::Entity>)> {
        match self.members.get(&id) {
            Some(entity) => (!entity.removed && self.accessible_section(entity.section)).then_some((Member::Entity(id), Some(entity))),
            None => self.players.get(&id).map(|present| (Member::Player(present.connection), None)),
        }
    }

    pub fn members_with_entities(&self) -> impl Iterator<Item = (Member, Option<&super::Entity>)> + '_ {
        let mut last: Option<(i64, bool)> = None;
        self.order.iter().filter_map(move |&Listed { id, .. }| {
            let Some(entity) = self.members.get(&id) else {
                return self.players.get(&id).map(|present| (Member::Player(present.connection), None));
            };
            if entity.removed {
                return None;
            }
            let accessible = match last {
                Some((section, accessible)) if section == entity.section => accessible,
                _ => self.accessible_section(entity.section),
            };
            last = Some((entity.section, accessible));
            accessible.then_some((Member::Entity(id), Some(&**entity)))
        })
    }

    pub fn members_in_order(&self) -> impl Iterator<Item = &super::Entity> + '_ {
        self.order.iter().filter_map(|listed| self.members.get(&listed.id)).map(|entity| &**entity).filter(|entity| !entity.removed)
    }

    pub(in crate::game) fn passing_members<'a, T: 'a>(&'a self, wanted: impl Fn(usize) -> Option<T> + 'a) -> impl Iterator<Item = Passing<T>> + 'a {
        self.order.iter().filter_map(move |listed| {
            let wanted = wanted(listed.kind as usize)?;
            let facts = self.facts_in_slot(listed.id, listed.slot).filter(|facts| !facts.gone && !facts.stays)?;
            let position = self.spot_in_slot(listed.id, listed.slot)?.position;
            Some(Passing { kind: listed.kind as usize, wanted, position, mob: facts.mob })
        })
    }

    pub fn members_near(&self, area: &Aabb) -> Vec<Member> {
        self.sections.search(area).into_iter().filter_map(|id| self.member(id)).collect()
    }

    pub fn entity_with_uuid(&self, uuid: u128) -> Option<i32> {
        let found = |entity: &&Box<super::entity::Entity>| !entity.removed && entity.uuid == uuid && self.accessible_section(entity.section);
        let mut indexed = self.by_uuid.get(&uuid)?.iter().filter_map(|id| self.members.get(id)).filter(found);
        let first = indexed.next()?;
        if indexed.next().is_none() {
            return Some(first.id);
        }
        self.members.values().find(found).map(|entity| entity.id)
    }

    pub(super) fn unindex_uuid(&mut self, uuid: u128, id: i32) {
        if let Some(ids) = self.by_uuid.get_mut(&uuid) {
            ids.retain(|indexed| *indexed != id);
            if ids.is_empty() {
                self.by_uuid.remove(&uuid);
            }
        }
    }

    pub fn member(&self, id: i32) -> Option<Member> {
        self.member_with_entity(id).map(|(member, _)| member)
    }
}

impl Game {
    pub(in crate::game) fn place_players(&mut self) {
        let Game { joined, peers, entities, .. } = self;
        for id in joined.iter() {
            let Some(Listener::Play(player)) = peers.get_mut(id).map(|peer| &mut peer.listener) else {
                continue;
            };
            if player.take_unplaced()
                && let Some(store) = entities.get_mut(player.level_index())
            {
                store.move_player(player.entity_id(), player.position());
            }
        }
    }

    pub(in crate::game) fn place_player(&mut self, id: ConnectionId) {
        let Some(Listener::Play(player)) = self.peers.get_mut(&id).map(|peer| &mut peer.listener) else {
            return;
        };
        if player.take_unplaced()
            && let Some(store) = self.entities.get_mut(player.level_index())
        {
            store.move_player(player.entity_id(), player.position());
        }
    }

    pub(in crate::game) fn forget_scores(&mut self, uuid: u128) {
        let mut packets = Vec::new();
        self.scoreboard.entity_removed(uuid, &mut packets);
        self.scoreboard_packets(packets);
    }
}

impl Game {
    pub(super) fn living_near(&self, level: usize, area: &Aabb) -> Vec<Living> {
        let mut living = Vec::new();
        for member in self.entities[level].members_near(area) {
            let found = match member {
                Member::Player(connection) => self.player(connection).filter(|player| !player.is_spectator()).map(|player| (player.bounding_box(&self.shared), player.position())),
                Member::Entity(id) => self.entities[level]
                    .get(id)
                    .filter(|entity| matches!(entity.behavior, Behavior::Mob(_)))
                    .map(|entity| (entity.bounding_box(), entity.body.position)),
            };
            if let Some((found, position)) = found.filter(|(found, _)| found.intersects(area)) {
                living.push(Living { member, position, height: found.max[1] - found.min[1] });
            }
        }
        living
    }
}
