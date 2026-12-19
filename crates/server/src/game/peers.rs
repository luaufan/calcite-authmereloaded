use std::ops::Deref;

use calcite_world::pos_hash::PosMap;

use super::Peer;
use crate::messages::ConnectionId;

#[derive(Default)]
pub(super) struct Peers {
    map: PosMap<ConnectionId, Peer>,
    clock: u64,
}

impl Deref for Peers {
    type Target = PosMap<ConnectionId, Peer>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl Peers {
    pub fn get_mut(&mut self, id: &ConnectionId) -> Option<&mut Peer> {
        self.clock += 1;
        let peer = self.map.get_mut(id)?;
        peer.stamp = self.clock;
        Some(peer)
    }

    pub fn insert(&mut self, id: ConnectionId, mut peer: Peer) -> Option<Peer> {
        self.clock += 1;
        peer.stamp = self.clock;
        self.map.insert(id, peer)
    }

    pub fn remove(&mut self, id: &ConnectionId) -> Option<Peer> {
        self.clock += 1;
        self.map.remove(id)
    }

    pub fn stamp(&self, id: &ConnectionId) -> Option<u64> {
        self.map.get(id).map(|peer| peer.stamp)
    }
}
