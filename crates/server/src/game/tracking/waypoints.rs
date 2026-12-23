use calcite_world::pos_hash::PosMap;

use super::connection::Connection;
use crate::config::Tracking;
use crate::game::play::{Emblem, WaypointReceiver, WaypointSource};
use crate::messages::ConnectionId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Transmitter {
    Player(ConnectionId),
    Entity(i32),
}

pub struct Lookout<'a> {
    pub source: &'a dyn Fn(Transmitter) -> Option<WaypointSource>,
    pub receiver: &'a dyn Fn(ConnectionId) -> Option<WaypointReceiver>,
    pub emblem: &'a dyn Fn(Transmitter) -> Option<Emblem>,
    pub send: &'a dyn Fn(ConnectionId, Vec<u8>),
    pub tuning: &'a Tracking,
    pub locator_bar: bool,
}

#[derive(Default)]
pub struct Waypoints {
    players: Vec<ConnectionId>,
    waypoints: Vec<Transmitter>,
    sorted: Vec<Transmitter>,
    connections: PosMap<ConnectionId, Row>,
}

impl Waypoints {
    pub fn transmitters(&self) -> &[Transmitter] {
        &self.waypoints
    }

    pub fn tracks(&self, waypoint: Transmitter) -> bool {
        self.sorted.binary_search(&waypoint).is_ok()
    }

    pub fn track_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        if let Err(index) = self.sorted.binary_search(&waypoint) {
            self.sorted.insert(index, waypoint);
            self.waypoints.push(waypoint);
        }
        for player in self.players.clone() {
            self.connect(lookout, player, waypoint);
        }
    }

    pub fn update_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        let Ok(rank) = self.sorted.binary_search(&waypoint) else {
            return;
        };
        if !lookout.locator_bar {
            return;
        }
        let Some(source) = (lookout.source)(waypoint) else {
            return;
        };
        let mut unconnected = Vec::new();
        for index in 0..self.players.len() {
            let player = self.players[index];
            if Transmitter::Player(player) == waypoint {
                continue;
            }
            let Some(receiver) = (lookout.receiver)(player) else {
                continue;
            };
            let connected = self.connections.get_mut(&player).is_some_and(|row| match row.find_near(rank, &waypoint) {
                Ok(at) => row.refresh(lookout, player, at, &source, &receiver),
                Err(_) => false,
            });
            if !connected {
                unconnected.push((player, receiver));
            }
        }
        for (player, receiver) in unconnected {
            self.create_connection(lookout, player, waypoint, &source, &receiver);
        }
    }

    pub fn untrack_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        if let Some(source) = (lookout.source)(waypoint) {
            for player in self.players.clone() {
                if self.disconnect(player, waypoint).is_some() {
                    (lookout.send)(player, Connection::disconnect(&source, lookout.tuning));
                }
            }
        }
        self.waypoints.retain(|&other| other != waypoint);
        self.sorted.retain(|&other| other != waypoint);
    }

    pub fn add_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        if !self.players.contains(&player) {
            self.players.push(player);
        }
        for waypoint in self.waypoints.clone() {
            self.connect(lookout, player, waypoint);
        }
        if (lookout.source)(Transmitter::Player(player)).is_some_and(|source| source.transmit_range > 0.0) {
            self.track_waypoint(lookout, Transmitter::Player(player));
        }
    }

    pub fn update_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        if !lookout.locator_bar {
            return;
        }
        let Some(receiver) = (lookout.receiver)(player) else {
            return;
        };
        if let Some(row) = self.connections.get_mut(&player) {
            let mut at = 0;
            while at < row.waypoints.len() {
                let waypoint = row.waypoints[at];
                let kept = match (lookout.source)(waypoint) {
                    Some(source) if waypoint != Transmitter::Player(player) => row.refresh(lookout, player, at, &source, &receiver),
                    _ => true,
                };
                if kept {
                    at += 1;
                }
            }
        }
        if self.connected_to_all(player) {
            return;
        }
        let row = self.connections.get(&player);
        let unconnected: Vec<Transmitter> = self
            .waypoints
            .iter()
            .copied()
            .filter(|waypoint| !row.is_some_and(|row| row.find(waypoint).is_ok()))
            .collect();
        for waypoint in unconnected {
            if let Some(source) = (lookout.source)(waypoint) {
                self.create_connection(lookout, player, waypoint, &source, &receiver);
            }
        }
    }

    pub fn update_all_players(&mut self, lookout: &Lookout) {
        for player in self.players.clone() {
            self.update_player(lookout, player);
        }
    }

    pub fn break_all_connections(&mut self, lookout: &Lookout) {
        for (player, row) in std::mem::take(&mut self.connections) {
            for waypoint in row.keys() {
                if let Some(source) = (lookout.source)(waypoint) {
                    (lookout.send)(player, Connection::disconnect(&source, lookout.tuning));
                }
            }
        }
    }

    pub fn remove_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        for waypoint in self.connected_to(player) {
            self.disconnect(player, waypoint);
            if let Some(source) = (lookout.source)(waypoint) {
                (lookout.send)(player, Connection::disconnect(&source, lookout.tuning));
            }
        }
        self.untrack_waypoint(lookout, Transmitter::Player(player));
        self.players.retain(|&other| other != player);
    }

    pub fn remake_connections(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        for player in self.players.clone() {
            self.connect(lookout, player, waypoint);
        }
    }

    fn connected_to(&self, player: ConnectionId) -> Vec<Transmitter> {
        self.connections.get(&player).map(Row::keys).unwrap_or_default()
    }

    fn connected_to_all(&self, player: ConnectionId) -> bool {
        let connected = self.connections.get(&player).map_or(&[][..], |row| row.waypoints.as_slice());
        let mut at = 0;
        for &waypoint in &self.sorted {
            if waypoint == Transmitter::Player(player) {
                continue;
            }
            while at < connected.len() && connected[at] < waypoint {
                at += 1;
            }
            if at == connected.len() || connected[at] != waypoint {
                return false;
            }
        }
        true
    }

    fn disconnect(&mut self, player: ConnectionId, waypoint: Transmitter) -> Option<Connection> {
        self.connections.get_mut(&player)?.remove(&waypoint)
    }

    fn connect(&mut self, lookout: &Lookout, player: ConnectionId, waypoint: Transmitter) {
        if Transmitter::Player(player) == waypoint || !lookout.locator_bar {
            return;
        }
        let Some(source) = (lookout.source)(waypoint) else {
            return;
        };
        let Some(receiver) = (lookout.receiver)(player) else {
            return;
        };
        self.create_connection(lookout, player, waypoint, &source, &receiver);
    }

    fn create_connection(&mut self, lookout: &Lookout, player: ConnectionId, waypoint: Transmitter, source: &WaypointSource, receiver: &WaypointReceiver) {
        if Transmitter::Player(player) == waypoint || !lookout.locator_bar {
            return;
        }
        match Connection::make(source, receiver, lookout.tuning, &|| (lookout.emblem)(waypoint)) {
            Some(connection) => {
                (lookout.send)(player, connection.connect(source, lookout.tuning));
                self.connections.entry(player).or_default().insert(waypoint, connection);
            }
            None => {
                if self.disconnect(player, waypoint).is_some() {
                    (lookout.send)(player, Connection::disconnect(source, lookout.tuning));
                }
            }
        }
    }
}

#[derive(Default)]
struct Row {
    waypoints: Vec<Transmitter>,
    connections: Vec<Connection>,
}

impl Row {
    fn find(&self, waypoint: &Transmitter) -> Result<usize, usize> {
        self.waypoints.binary_search(waypoint)
    }

    fn find_near(&self, rank: usize, waypoint: &Transmitter) -> Result<usize, usize> {
        [rank, rank.wrapping_sub(1)].into_iter().find(|&at| self.waypoints.get(at) == Some(waypoint)).map_or_else(|| self.find(waypoint), Ok)
    }

    fn keys(&self) -> Vec<Transmitter> {
        self.waypoints.clone()
    }

    fn insert(&mut self, waypoint: Transmitter, connection: Connection) {
        match self.find(&waypoint) {
            Ok(index) => self.connections[index] = connection,
            Err(index) => {
                self.waypoints.insert(index, waypoint);
                self.connections.insert(index, connection);
            }
        }
    }

    fn remove(&mut self, waypoint: &Transmitter) -> Option<Connection> {
        let index = self.find(waypoint).ok()?;
        Some(self.remove_at(index))
    }

    fn remove_at(&mut self, index: usize) -> Connection {
        self.waypoints.remove(index);
        self.connections.remove(index)
    }

    fn refresh(&mut self, lookout: &Lookout, player: ConnectionId, at: usize, source: &WaypointSource, receiver: &WaypointReceiver) -> bool {
        let (waypoint, connection) = (self.waypoints[at], &mut self.connections[at]);
        if let Ok(update) = connection.refresh(source, receiver, lookout.tuning) {
            if let Some(packet) = update {
                (lookout.send)(player, packet);
            }
            return true;
        }
        match Connection::make(source, receiver, lookout.tuning, &|| (lookout.emblem)(waypoint)) {
            Some(fresh) => {
                (lookout.send)(player, fresh.connect(source, lookout.tuning));
                *connection = fresh;
                true
            }
            None => {
                self.remove_at(at);
                (lookout.send)(player, Connection::disconnect(source, lookout.tuning));
                false
            }
        }
    }
}
