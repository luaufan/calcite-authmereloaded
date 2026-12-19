use calcite_world::pos_hash::PosMap;

use calcite_data::attribute_ids::WAYPOINT_TRANSMIT_RANGE;

use super::player_of;
use super::signals::Lens;
use super::waypoints::Transmitter;
use crate::game::entities::{Behavior, Entities, mirrored_team};
use crate::game::play::{Emblem, Leaver, LocatorIcon, WaypointSource, read_locator_icon, write_locator_icon};
use crate::game::scoreboard::Scoreboard;
use crate::game::{Game, Peer};
use crate::messages::ConnectionId;
use crate::world::loot_world::ScoreMirror;

fn carried_uuids(store: &Entities, peers: &PosMap<ConnectionId, Peer>, id: i32, out: &mut Vec<u128>) {
    let Some(entity) = store.get(id) else {
        return;
    };
    for &passenger in &entity.passengers {
        let uuid = match store.player_connection(passenger) {
            Some(connection) => player_of(peers, connection).map(|player| player.profile.id),
            None => store.get(passenger).map(|rider| rider.uuid),
        };
        out.extend(uuid);
        carried_uuids(store, peers, passenger, out);
    }
}

pub(super) fn entity_source(store: &Entities, id: i32, peers: &PosMap<ConnectionId, Peer>) -> Option<WaypointSource> {
    let entity = store.get(id)?;
    let Behavior::Mob(mob) = &entity.behavior else {
        return None;
    };
    let mut carried = Vec::new();
    carried_uuids(store, peers, id, &mut carried);
    Some(WaypointSource {
        uuid: entity.uuid,
        position: entity.body.position,
        transmit_range: mob.living.attributes.value(WAYPOINT_TRANSMIT_RANGE),
        spectator: false,
        first_tick: entity.first_tick,
        carried,
    })
}

pub(super) fn entity_emblem(store: &Entities, id: i32, (board, teams): (&Scoreboard, &ScoreMirror), style: &str) -> Option<Emblem> {
    let entity = store.get(id)?;
    let Behavior::Mob(mob) = &entity.behavior else {
        return None;
    };
    Some(Emblem {
        team_color: mirrored_team(entity, store, teams).and_then(|team| board.team(&team)?.color),
        icon: read_locator_icon(&mob.living.kept, style),
    })
}

pub(super) fn transmitter_level(entities: &[Entities], level: usize, id: i32) -> usize {
    if entities[level].get(id).is_some() {
        return level;
    }
    (0..entities.len()).find(|&other| entities[other].get(id).is_some()).unwrap_or(level)
}

fn transmitting(store: &Entities, id: i32) -> bool {
    store.get(id).is_some_and(|entity| matches!(&entity.behavior, Behavior::Mob(mob) if mob.living.attributes.value(WAYPOINT_TRANSMIT_RANGE) > 0.0))
}

impl Game {
    pub(in crate::game) fn track_created_waypoint(&mut self, level: usize, id: i32) {
        if transmitting(&self.entities[level], id) {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, Transmitter::Entity(id)));
        }
    }

    pub(in crate::game) fn leaving_waypoint(&self, level: usize, id: i32) -> Option<Leaver> {
        if !self.sights[level].waypoints.tracks(Transmitter::Entity(id)) {
            return None;
        }
        Some(Leaver {
            source: entity_source(&self.entities[level], id, &self.peers)?,
            receiver: None,
            emblem: entity_emblem(&self.entities[level], id, (&self.scoreboard, &self.shared.world.loot.scores), &self.shared.settings.tracking.waypoint_style)?,
        })
    }

    pub(in crate::game) fn untrack_left_waypoint(&mut self, level: usize, id: i32, leaving: Option<Leaver>) {
        let Some(beacon) = leaving else {
            return;
        };
        let waypoint = Transmitter::Entity(id);
        self.with_waypoints(level, Lens::Leaving(waypoint, beacon), |waypoints, lookout| waypoints.untrack_waypoint(lookout, waypoint));
    }

    pub(in crate::game) fn update_entity_waypoint(&mut self, level: usize, id: i32) {
        let waypoint = Transmitter::Entity(id);
        let moved = self.entities[level].get(id).is_some_and(|entity| !entity.first_tick && !entity.removed);
        if moved && transmitting(&self.entities[level], id) && self.sights[level].waypoints.tracks(waypoint) {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.update_waypoint(lookout, waypoint));
        }
    }

    pub(in crate::game) fn refresh_entity_transmitting(&mut self, level: usize, id: i32) {
        if !matches!(self.entities[level].get(id).map(|entity| &entity.behavior), Some(Behavior::Mob(mob)) if mob.living.transmit_changed) {
            return;
        }
        let changed = match self.entities[level].get_mut(id).map(|entity| &mut entity.behavior) {
            Some(Behavior::Mob(mob)) => std::mem::take(&mut mob.living.transmit_changed),
            _ => false,
        };
        if !changed {
            return;
        }
        let waypoint = Transmitter::Entity(id);
        if transmitting(&self.entities[level], id) {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, waypoint));
        } else {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.untrack_waypoint(lookout, waypoint));
        }
    }

    pub(in crate::game) fn entity_transmitter_level(&self, level: usize, id: i32) -> usize {
        transmitter_level(&self.entities, level, id)
    }

    pub(in crate::game) fn change_entity_locator_icon(&mut self, manager: usize, (level, id): (usize, i32), change: impl FnOnce(&mut LocatorIcon)) {
        let waypoint = Transmitter::Entity(id);
        self.with_waypoints(manager, Lens::Current, |waypoints, lookout| waypoints.untrack_waypoint(lookout, waypoint));
        let style = self.shared.settings.tracking.waypoint_style.clone();
        if let Some(Behavior::Mob(mob)) = self.entities[level].get_mut(id).map(|entity| &mut entity.behavior) {
            let mut icon = read_locator_icon(&mob.living.kept, &style);
            change(&mut icon);
            write_locator_icon(&mut mob.living.kept, &icon, &style);
        }
        self.with_waypoints(manager, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, waypoint));
    }
}
