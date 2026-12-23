mod connection;
mod entity;
mod icons;
mod mob_waypoints;
mod roster;
mod signals;
mod waypoints;

use std::sync::Arc;

use calcite_java::OpenHashMap;
use calcite_world::pos_hash::{PosMap, PosSet};
use calcite_java::mth::floor;
use calcite_protocol::play;

use super::component::PLAYER_ENTITY;
use super::entities::{Entities, Entity, shot_owner_id};
use super::play::{Grounds, Leaver, Live, PlayListener, Scores, Watcher, chunk_of};
use super::{Game, Listener, Peer, send};
use crate::messages::{Command, ConnectionId};
use entity::{Audience, Pace, Synced};
use roster::{Roster, Row};
use signals::Lens;
use waypoints::Waypoints;

pub(in crate::game) use waypoints::Transmitter;

pub use entity::{Riding, Subject};

const BLOCKS_PER_CHUNK: i32 = 16;
const SECTION_SHIFT: i32 = 4;
const ENTITY_TYPES: &str = "minecraft:entity_type";

pub struct Sightlines {
    entities: OpenHashMap<i32, Tracked>,
    roster: Roster,
    seeing: PosMap<ConnectionId, PosSet<i32>>,
    waypoints: Waypoints,
    player_type: i32,
}

impl Sightlines {
    pub fn new() -> Sightlines {
        let player_type = calcite_data::registry(ENTITY_TYPES)
            .and_then(|registry| registry.id_of(PLAYER_ENTITY))
            .expect("vanilla registers the player entity type");
        Sightlines {
            entities: OpenHashMap::default(),
            roster: Roster::default(),
            seeing: PosMap::default(),
            waypoints: Waypoints::default(),
            player_type: player_type as i32,
        }
    }

    pub fn trackers(&self, id: i32) -> &[ConnectionId] {
        self.entities.get(&id).map_or(&[], |tracked| &tracked.seen_by)
    }

    pub fn untrack(&mut self, id: i32) -> Vec<ConnectionId> {
        self.roster.outdate();
        let viewers = self.entities.remove(&id).map(|tracked| tracked.seen_by).unwrap_or_default();
        self.unsee(id, &viewers);
        viewers
    }

    fn track(&mut self, id: i32, tracked: Tracked) {
        for &viewer in &tracked.seen_by {
            self.seeing.entry(viewer).or_default().insert(id);
        }
        self.roster.outdate();
        if let Some(old) = self.entities.insert(id, tracked) {
            let kept: Vec<ConnectionId> = old.seen_by.into_iter().filter(|viewer| !self.entities.get(&id).is_some_and(|tracked| tracked.seen_by.contains(viewer))).collect();
            self.unsee(id, &kept);
        }
    }

    fn unsee(&mut self, id: i32, viewers: &[ConnectionId]) {
        for viewer in viewers {
            if let Some(seen) = self.seeing.get_mut(viewer) {
                seen.remove(&id);
            }
        }
    }

    pub fn unpairing(&self, id: i32) -> Vec<Vec<u8>> {
        unpairing(id, self.entities.get(&id).and_then(|tracked| tracked.boss_bar.as_deref()))
    }
}

fn unpairing(id: i32, boss_bar: Option<&u128>) -> Vec<Vec<u8>> {
    boss_bar.copied().map(play::remove_boss_bar).into_iter().chain([play::remove_entities(&[id])]).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Player(ConnectionId),
    Entity,
}

struct Tracked {
    owner: Owner,
    slot: u32,
    kind: i32,
    range: i32,
    interval: i32,
    track_delta: bool,
    last_section: [i32; 3],
    section_changed: bool,
    seen_by: Vec<ConnectionId>,
    synced: Box<Synced>,
    boss_bar: Option<Box<u128>>,
}

impl Game {
    pub(super) fn start_tracking(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let level = player.level_index();
        let live = player.live();
        let tracked = Tracked {
            owner: Owner::Player(id),
            slot: crate::game::entities::NO_SLOT,
            kind: self.sights[level].player_type,
            range: self.shared.settings.tracking.player_range_chunks * BLOCKS_PER_CHUNK,
            interval: self.shared.settings.play.player_update_interval as i32,
            track_delta: false,
            last_section: section_of(live.position),
            section_changed: false,
            seen_by: Vec::new(),
            synced: Box::new(Synced::new(&live, player.tracked_data())),
            boss_bar: None,
        };
        self.entities[level].add_player(live.id, id, live.position);
        self.sights[level].track(live.id, tracked);
        for viewer in self.level_players(level) {
            self.update_player(level, live.id, viewer);
        }
        for entity in self.tracked_ids(level) {
            if entity != live.id {
                self.update_player(level, entity, id);
            }
        }
        let Some((transmit_range, receive_range)) = self.player(id).map(|player| (player.transmit_range(), player.receive_range())) else {
            return;
        };
        if receive_range > 0.0 {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.add_player(lookout, id));
        }
        if transmit_range > 0.0 {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, Transmitter::Player(id)));
        }
    }

    pub(super) fn forget_seen(&mut self, id: ConnectionId, level: usize) {
        let Some(peer) = self.peers.get(&id) else {
            return;
        };
        for (entity, tracked) in self.sights[level].entities.iter_mut() {
            if let Ok(index) = tracked.seen_by.binary_search(&id) {
                tracked.seen_by.remove(index);
                for packet in unpairing(*entity, tracked.boss_bar.as_deref()) {
                    send(&peer.commands, packet);
                }
            }
        }
        self.sights[level].seeing.remove(&id);
    }

    pub(super) fn stop_tracking(&mut self, id: ConnectionId, player: &PlayListener) {
        let living = crate::game::entities::mob::player_living(&self.player_glimpse(player));
        self.entities[player.level_index()].depart_player(player.entity_id(), living);
        let leaver = player.leaver(&self.scoreboard, &self.shared.settings.tracking.waypoint_style);
        self.untrack(id, player.level_index(), player.entity_id(), leaver);
    }

    pub(super) fn untrack(&mut self, id: ConnectionId, level: usize, entity: i32, leaver: Leaver) {
        self.untrack_entity(id, level, entity);
        self.leave_waypoints(id, level, leaver);
    }

    pub(super) fn untrack_entity(&mut self, id: ConnectionId, level: usize, entity: i32) {
        self.entities[level].forget_rider(entity);
        self.entities[level].remove_player(entity);
        let sight = &mut self.sights[level];
        for tracked in sight.entities.values_mut() {
            if let Ok(index) = tracked.seen_by.binary_search(&id) {
                tracked.seen_by.remove(index);
            }
        }
        sight.seeing.remove(&id);
        sight.roster.outdate();
        if let Some(tracked) = sight.entities.remove(&entity) {
            sight.unsee(entity, &tracked.seen_by);
            let removed = play::remove_entities(&[entity]);
            for viewer in tracked.seen_by {
                if let Some(peer) = self.peers.get(&viewer) {
                    send(&peer.commands, removed.clone());
                }
            }
        }
    }

    pub(super) fn leave_waypoints(&mut self, id: ConnectionId, level: usize, leaver: Leaver) {
        self.with_waypoints(level, Lens::Leaving(Transmitter::Player(id), leaver), |waypoints, lookout| {
            waypoints.remove_player(lookout, id);
        });
    }

    pub(super) fn update_player_waypoint(&mut self, name: &str) {
        let Some(id) = self.player_by_name(name) else {
            return;
        };
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.remake_connections(lookout, Transmitter::Player(id)));
    }

    pub(super) fn update_team_waypoints(&mut self, members: &[String]) {
        for level in 0..self.sights.len() {
            for member in members {
                if let Some(id) = self.player_by_name(member) {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.remake_connections(lookout, Transmitter::Player(id)));
                }
            }
        }
    }

    pub(super) fn start_tracking_entity(&mut self, level: usize, id: i32, seen: Option<ConnectionId>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let definition = entity.definition();
        let range = definition.tracking_range * BLOCKS_PER_CHUNK;
        if range == 0 {
            return;
        }
        let live = entity.live();
        let tracked = Tracked {
            owner: Owner::Entity,
            slot: entity.slot,
            kind: entity.kind as i32,
            range,
            interval: definition.update_interval,
            track_delta: definition.track_deltas,
            last_section: section_of(live.position),
            section_changed: false,
            seen_by: seen.into_iter().collect(),
            synced: Box::new(Synced::new(&live, entity.data.pairing(id))),
            boss_bar: super::entities::mob::boss_bar(entity).map(Box::new),
        };
        self.sights[level].track(id, tracked);
        for viewer in self.level_players(level) {
            self.update_player(level, id, viewer);
        }
    }

    pub(super) fn send_to_entity_trackers(&self, level: usize, id: i32, packet: &[u8]) {
        let packet = crate::messages::SharedPacket::new(packet);
        for viewer in self.sights[level].trackers(id) {
            send_shared(&self.peers, *viewer, &packet);
        }
    }

    pub(super) fn stop_tracking_entity(&mut self, level: usize, id: i32) {
        let removed = self.sights[level].unpairing(id);
        for viewer in self.sights[level].untrack(id) {
            if let Some(peer) = self.peers.get(&viewer) {
                for packet in &removed {
                    send(&peer.commands, packet.clone());
                }
            }
        }
    }

    pub(super) fn tick_tracking(&mut self, level: usize) {
        self.apply_tracking_changes(level);
        let players = self.level_players(level);
        for id in &players {
            if let Some(Peer {
                listener: Listener::Play(player),
                commands,
                ..
            }) = self.peers.get_mut(id)
            {
                player.update_chunks(commands, &mut self.shared);
            }
        }
        let Sightlines { entities, roster, .. } = &mut self.sights[level];
        let mut rows = roster.lend(entities);
        let mut moved = Vec::new();
        for row in &mut rows {
            let position = match row.owner {
                Owner::Player(player) => self.player(player).map(|player| player.placement().0),
                Owner::Entity => self.entities[level].spot_in_slot(row.id, row.slot).map(|spot| spot.position),
            };
            let Some(section) = position.map(section_of).filter(|&section| section != row.section) else {
                continue;
            };
            for &viewer in &players {
                self.update_player(level, row.id, viewer);
            }
            if let Owner::Player(player) = row.owner {
                moved.push(player);
            }
            row.section = section;
            if let Some(tracked) = self.sights[level].entities.get_mut(&row.id) {
                tracked.last_section = section;
                tracked.section_changed = true;
            }
        }
        self.sights[level].roster.give_back(rows);
        for viewer in moved {
            self.update_viewer(level, viewer);
        }
    }

    pub(super) fn send_entity_changes(&mut self, level: usize) {
        let minecart_steps = self.experimental_carts();
        let Sightlines { entities, roster, .. } = &mut self.sights[level];
        let rows = roster.lend(entities);
        for &Row { id: entity, slot, section: [x, _, z], owner, .. } in &rows {
            let steady = owner == Owner::Entity && self.entities[level].facts_in_slot(entity, slot).is_some_and(|facts| facts.steady);
            let ticking = steady && self.entity_ticking(level, (x, z));
            let Some(tracked) = self.sights[level].entities.get_mut(&entity) else {
                continue;
            };
            if steady && !ticking && !tracked.section_changed {
                continue;
            }
            if steady && tracked.synced.pass_steadily(tracked.interval) {
                tracked.section_changed = false;
                continue;
            }
            let (owner, section_changed, [x, _, z], tick_count) = (tracked.owner, tracked.section_changed, tracked.last_section, tracked.synced.tick_count());
            let Some((_, needs_sync)) = self.placement_of(level, entity, owner) else {
                continue;
            };
            if section_changed || needs_sync || self.entity_ticking(level, (x, z)) {
                if owner == Owner::Entity {
                    self.tick_framed_map(level, entity, tick_count);
                }
                self.send_changes(level, entity, minecart_steps);
            }
        }
        self.sights[level].roster.give_back(rows);
    }

    pub(super) fn player_moved(&mut self, id: ConnectionId, delta: [f64; 3], others: &mut Vec<Vec<u8>>) {
        let waypoint_at = self.flush_signals_moved(id);
        self.move_in_chunk_map_after(id, waypoint_at);
        let obstacles = self.disk_obstacles(id);
        let colliders = self.teleport_facts(id);
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: others,
            };
            let kept = player.set_teleport_facts(colliders);
            player.land_pending(&mut Grounds {
                commands,
                shared: &mut self.shared,
                scores: &mut scores,
                obstacles: &obstacles,
            });
            player.set_teleport_facts(kept);
        }
        self.flush_signals(id);
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: others,
            };
            player.award_movement(delta, commands, &self.shared, &mut scores);
        }
    }

    pub(super) fn move_in_chunk_map(&mut self, id: ConnectionId) {
        self.move_in_chunk_map_after(id, None);
    }

    fn move_in_chunk_map_after(&mut self, id: ConnectionId, waypoint_at: Option<[f64; 3]>) {
        let Some(player) = self.player(id).filter(|player| !player.is_removed()) else {
            return;
        };
        let level = player.level_index();
        let own = player.entity_id();
        let position = player.position();
        self.entities[level].move_player(own, position);
        if self.sights[level].entities.contains_key(&own) {
            for viewer in self.level_players(level) {
                self.update_player(level, own, viewer);
            }
        }
        self.update_viewer(level, id);
        self.move_chunk_tickets(id);
        let mut view_changed = false;
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            view_changed = player.update_chunks(commands, &mut self.shared);
        }
        if (view_changed || waypoint_at != Some(position)) && self.player(id).is_some_and(|player| player.receive_range() > 0.0) {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.update_player(lookout, id));
        }
    }

    fn update_player(&mut self, level: usize, entity: i32, viewer: ConnectionId) {
        let Game { sights, peers, shared, entities, .. } = self;
        let Sightlines { entities: tracked_entities, seeing, .. } = &mut sights[level];
        let Some(tracked) = tracked_entities.get_mut(&entity) else {
            return;
        };
        let Some(Peer { listener: Listener::Play(watching), commands, .. }) = peers.get(&viewer) else {
            return;
        };
        let sight = Sight { viewer, watching, watcher: watching.watcher(shared.properties.view_distance), commands, shared };
        refresh_sight(&sight, (level, entity, tracked), seeing.entry(viewer).or_default(), peers, entities);
    }

    fn update_viewer(&mut self, level: usize, viewer: ConnectionId) {
        let Game { sights, peers, shared, entities, .. } = self;
        let Some(Peer { listener: Listener::Play(watching), commands, .. }) = peers.get(&viewer) else {
            return;
        };
        let sight = Sight { viewer, watching, watcher: watching.watcher(shared.properties.view_distance), commands, shared };
        let Sightlines { entities: tracked_entities, roster, seeing, .. } = &mut sights[level];
        let seen = seeing.entry(viewer).or_default();
        for &entity in roster.concerned(tracked_entities, &sight, &entities[level], seen) {
            if let Some(tracked) = tracked_entities.get_mut(&entity) {
                refresh_sight(&sight, (level, entity, tracked), seen, peers, entities);
            }
        }
    }

    fn send_changes(&mut self, level: usize, entity: i32, minecart_steps: bool) {
        let Game {
            sights,
            peers,
            shared,
            entities,
            ..
        } = self;
        let Some(tracked) = sights[level].entities.get_mut(&entity) else {
            return;
        };
        tracked.section_changed = false;
        let (stepped, riding) = match tracked.owner {
            Owner::Player(owner) => (true, player_riding(&entities[level], peers, owner)),
            Owner::Entity => match entities[level].get(entity) {
                Some(found) => (found.interpolates_in_steps(), entities[level].riding_for(found)),
                None => (false, Riding::default()),
            },
        };
        let pace = Pace {
            interval: tracked.interval,
            track_delta: tracked.track_delta,
            stepped,
            tuning: &shared.settings.tracking,
            minecart_steps,
        };
        let changes = match tracked.owner {
            Owner::Player(owner) => match peers.get_mut(&owner) {
                Some(Peer {
                    listener: Listener::Play(player),
                    ..
                }) => tracked.synced.send_changes(player.as_mut(), &pace, riding),
                _ => return,
            },
            Owner::Entity => match entities[level].tracked_mut(entity) {
                Some(entity) => tracked.synced.send_changes(entity, &pace, riding),
                None => return,
            },
        };
        for (audience, packet) in changes {
            let packet = crate::messages::SharedPacket::new(packet);
            for viewer in &tracked.seen_by {
                send_shared(peers, *viewer, &packet);
            }
            if audience == Audience::TrackersAndSelf
                && let Owner::Player(owner) = tracked.owner
            {
                send_shared(peers, owner, &packet);
            }
        }
    }

    fn placement_of(&self, level: usize, entity: i32, owner: Owner) -> Option<([f64; 3], bool)> {
        match owner {
            Owner::Player(player) => self.player(player).map(PlayListener::placement),
            Owner::Entity => self.entities[level].get(entity).map(|entity| (entity.body.position, entity.body.needs_sync)),
        }
    }

    pub(super) fn level_players(&self, level: usize) -> Vec<ConnectionId> {
        self.entities[level]
            .players_in_order()
            .into_iter()
            .filter(|id| self.player(*id).is_some_and(|player| player.level_index() == level && !player.is_removed()))
            .collect()
    }

    fn tracked_ids(&self, level: usize) -> Vec<i32> {
        self.sights[level].entities.keys().copied().collect()
    }
}

pub(in crate::game) fn entity_pairing(entity: &Entity, shot_owner: Option<i32>) -> Vec<Vec<u8>> {
    let live = entity.live();
    let unridden = Riding::default();
    let data = shot_owner.unwrap_or_else(|| entity.add_entity_data());
    Synced::new(&live, entity.data.pairing(entity.id)).pairing(&live, entity, (entity.kind as i32, data), &unridden)
}

fn riding_of(entities: &Entities, peers: &PosMap<ConnectionId, Peer>, owner: Owner, entity: i32) -> Riding {
    match owner {
        Owner::Player(owner) => player_riding(entities, peers, owner),
        Owner::Entity => entities.riding(entity),
    }
}

fn player_riding(entities: &Entities, peers: &PosMap<ConnectionId, Peer>, owner: ConnectionId) -> Riding {
    Riding {
        passengers: Vec::new(),
        vehicle: player_of(peers, owner).and_then(PlayListener::vehicle).and_then(|vehicle| entities.carrier(vehicle)),
        leash_holder: None,
    }
}

struct Sight<'a> {
    viewer: ConnectionId,
    watching: &'a PlayListener,
    watcher: Watcher,
    commands: &'a crate::outbox::Outbox,
    shared: &'a super::shared::Shared,
}

impl Sight<'_> {
    fn view_blocks(&self) -> i32 {
        self.watcher.view_distance * BLOCKS_PER_CHUNK
    }

    fn within(&self, range: i32, position: [f64; 3]) -> bool {
        let range = f64::from(range);
        let dx = self.watcher.position[0] - position[0];
        let dz = self.watcher.position[2] - position[2];
        dx * dx + dz * dz <= range * range
    }

    fn reach(&self, range: i32) -> i32 {
        self.shared.scaled_tracking_range(range).min(self.view_blocks())
    }

    fn shows(&self, range: i32, [x, z]: [f64; 2]) -> bool {
        let position = [x, 0.0, z];
        self.within(self.reach(range), position) && !self.watcher.removed && self.watching.tracks_chunk(chunk_of(position))
    }

    fn is_beyond_view(&self, [x, z]: [f64; 2]) -> bool {
        let range = f64::from(self.view_blocks());
        let dx = self.watcher.position[0] - x;
        let dz = self.watcher.position[2] - z;
        dx * dx + dz * dz > range * range
    }
}

fn refresh_sight(sight: &Sight, (level, entity, tracked): (usize, i32, &mut Tracked), seen_here: &mut PosSet<i32>, peers: &PosMap<ConnectionId, Peer>, entities: &[Entities]) {
    let viewer = sight.viewer;
    if tracked.owner == Owner::Player(viewer) {
        return;
    }
    let player = match tracked.owner {
        Owner::Player(owner) => match player_of(peers, owner) {
            Some(player) => Some(player),
            None => return,
        },
        Owner::Entity => None,
    };
    let (position, carrying) = match player {
        Some(player) => (Subject::position(player), false),
        None => match entities[level].spot_in_slot(entity, tracked.slot) {
            Some(spot) => (spot.position, spot.carrying),
            None => return,
        },
    };
    let watcher = &sight.watcher;
    let effective_range = if carrying { tracked.range.max(entities[level].widest_passenger_range(entity) * BLOCKS_PER_CHUNK) } else { tracked.range };
    let near = sight.within(sight.reach(effective_range), position);
    let seen = if tracked.seen_by.is_empty() {
        false
    } else if tracked.seen_by.len() <= 4 {
        tracked.seen_by.contains(&viewer)
    } else {
        seen_here.contains(&entity)
    };
    if !near && !seen {
        return;
    }
    let shown = match player {
        Some(player) => shown_to(&player.live(), watcher),
        None => !watcher.removed,
    };
    let visible = near && shown && sight.watching.tracks_chunk(chunk_of(position));
    let commands = sight.commands;
    match (visible, seen) {
        (true, false) => {
            let subject: &dyn Subject = match player {
                Some(player) => player,
                None => match entities[level].get(entity) {
                    Some(entity) => entity,
                    None => return,
                },
            };
            let live = subject.live();
            let index = tracked.seen_by.binary_search(&viewer).unwrap_or_else(|index| index);
            tracked.seen_by.insert(index, viewer);
            seen_here.insert(entity);
            let shot_owner = match tracked.owner {
                Owner::Entity => entities[level].get(entity).and_then(|shot| shot_owner_id(entities, peers.keys().filter_map(|&id| player_of(peers, id)), shot)),
                Owner::Player(_) => None,
            };
            let data = shot_owner.unwrap_or_else(|| subject.add_entity_data());
            let riding = riding_of(&entities[level], peers, tracked.owner, entity);
            for packet in tracked.synced.pairing(&live, subject, (tracked.kind, data), &riding) {
                send(commands, packet);
            }
            if let Some(packet) = entities[level].get(entity).and_then(super::entities::mob::boss_bar_added) {
                send(commands, packet);
            }
        }
        (false, true) => {
            if let Ok(index) = tracked.seen_by.binary_search(&viewer) {
                tracked.seen_by.remove(index);
            }
            seen_here.remove(&entity);
            for packet in unpairing(entity, tracked.boss_bar.as_deref()) {
                send(commands, packet);
            }
        }
        _ => {}
    }
}

fn shown_to(live: &Live, watcher: &Watcher) -> bool {
    !watcher.removed && if watcher.spectator { !live.spectating } else { !live.spectator }
}

fn player_of(peers: &PosMap<ConnectionId, Peer>, id: ConnectionId) -> Option<&PlayListener> {
    match &peers.get(&id)?.listener {
        Listener::Play(player) => Some(player),
        _ => None,
    }
}

fn send_shared(peers: &PosMap<ConnectionId, Peer>, id: ConnectionId, packet: &Arc<crate::messages::SharedPacket>) {
    if let Some(peer) = peers.get(&id) {
        let _ = peer.commands.send(Command::SendShared(Arc::clone(packet)));
    }
}

fn section_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|value| floor(value) >> SECTION_SHIFT)
}
