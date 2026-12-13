use calcite_protocol::play;

use super::entities::controlling::controlling_player;
use super::entities::{Effect, Entity};
use super::Game;
use crate::messages::ConnectionId;

#[derive(Clone, Copy)]
pub(in crate::game) struct Controlled {
    controller: Option<ConnectionId>,
    old_movement: [f64; 3],
}

impl Controlled {
    pub(in crate::game) fn sync(self, entity: &mut Entity, effects: &mut Vec<Effect>) {
        let Some(connection) = self.controller else {
            return;
        };
        if !std::mem::take(&mut entity.sync_velocity) {
            return;
        }
        effects.push(Effect::ToPlayer(connection, play::set_entity_motion(entity.id, entity.body.delta)));
        entity.body.delta = self.old_movement;
    }
}

impl Game {
    pub(in crate::game) fn controlling_connection(&self, level: usize, entity: &Entity) -> Option<ConnectionId> {
        let store = &self.entities[level];
        let hands_of = |id: i32| store.player_connection(id).and_then(|connection| self.player(connection)).map(|player| player.hand_items());
        controlling_player(entity, hands_of).and_then(|id| store.player_connection(id))
    }

    pub(in crate::game) fn controlled(&self, level: usize, entity: &Entity) -> Controlled {
        Controlled { controller: self.controlling_connection(level, entity), old_movement: entity.body.delta }
    }
}
