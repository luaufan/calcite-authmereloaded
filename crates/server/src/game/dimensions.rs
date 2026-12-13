

use crate::outbox::Outbox;
use calcite_data::game_rule_ids::ALLOW_ENTERING_NETHER_USING_PORTALS;

use super::play::{Arrival, Broadcast, PlayListener, PortalUse, Relatives, Scores, Transition};
use super::{Game, Listener, Peer, Shared};
use crate::messages::ConnectionId;
use crate::world::chunk_map::{KINDS, PlayerId};
use crate::world::blocks::Pos;
use crate::world::portal_exit::Traveler;
use crate::world::portal_kind::{NETHER, PortalKind};

const PORTAL_TICKET_RADIUS: u8 = 3;

pub struct PortalTravel {
    pub transition: Transition,
    pub ticket: Option<PortalTicket>,
}

#[derive(Clone, Copy)]
pub struct PortalTicket {
    pub level: usize,
    pub at: Option<Pos>,
}

impl Game {
    pub(super) fn with_player<R>(&mut self, id: ConnectionId, act: impl FnOnce(&mut PlayListener, &Outbox, &mut Shared) -> R) -> Option<R> {
        let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) else {
            return None;
        };
        Some(act(player, commands, &mut self.shared))
    }

    pub(super) fn use_portal(&mut self, id: ConnectionId, used: PortalUse) {
        if let Some(travel) = self.portal_destination(id, used) {
            self.teleport_to_portal_destination(id, &travel);
        }
    }

    pub(super) fn spectate_portal(&mut self, id: ConnectionId, used: PortalUse) {
        match self.portal_destination(id, used) {
            Some(travel) => {
                self.set_camera(id, None);
                self.teleport_to_portal_destination(id, &travel);
            }
            None => {
                self.with_player(id, |player, commands, _| player.send_cannot_teleport(commands));
            }
        }
    }

    pub(super) fn portal_destination(&mut self, id: ConnectionId, used: PortalUse) -> Option<PortalTravel> {
        let travel = match used.kind {
            PortalKind::Nether => self.nether_portal_destination(id, used),
            PortalKind::End => self.end_portal_destination(id),
            PortalKind::Gateway => self.gateway_destination(id, used),
        };
        self.add_all_worldgen_entities();
        travel
    }

    pub(super) fn teleport_to_portal_destination(&mut self, id: ConnectionId, travel: &PortalTravel) {
        let world = &self.shared.world;
        if world.levels[travel.transition.level].name == NETHER && !world.rules.boolean(ALLOW_ENTERING_NETHER_USING_PORTALS) {
            return;
        }
        self.change_player_dimension(id, &travel.transition, travel.ticket);
    }

    fn nether_portal_destination(&mut self, id: ConnectionId, used: PortalUse) -> Option<PortalTravel> {
        let player = self.player(id)?;
        let from = player.level_index();
        let traveler = Traveler {
            position: player.position(),
            entry: used.entry,
            size: player.dimensions(&self.shared),
            spectator: player.is_spectator(),
            centers_forward: true,
        };
        let exit = self.shared.world.nether_exit(from, &traveler)?;
        Some(PortalTravel {
            transition: portal_transition(exit.level, exit.position, exit.y_turn),
            ticket: Some(PortalTicket { level: exit.level, at: exit.ticket }),
        })
    }

    pub(super) fn teleport_player_across(&mut self, id: ConnectionId, level: usize, (position, rotation, relatives): ([f64; 3], [f32; 2], Relatives)) {
        let Some(transition) = self.player(id).map(|player| player.command_transition(level, position, rotation, relatives)) else {
            return;
        };
        self.change_player_dimension(id, &transition, None);
        self.with_player(id, |player, _, shared| player.settle_after_command(shared, transition.rotation[0], relatives));
    }

    pub(super) fn change_player_dimension(&mut self, id: ConnectionId, transition: &Transition, ticket: Option<PortalTicket>) {
        if self.player(id).is_none_or(PlayListener::is_removed) {
            return;
        }
        self.with_player(id, |player, commands, _| player.warn_missing_respawn_block(transition, commands));
        self.remove_player_vehicle(id);
        let Some(old_level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        if old_level == transition.level {
            self.with_player(id, |player, commands, _| player.teleport_within_level(transition, commands));
            self.place_portal_ticket(id, ticket);
            return;
        }
        self.with_player(id, |player, commands, shared| player.begin_dimension_change(transition, commands, shared));
        self.leave_level(id, old_level);
        self.receive_waypoints_at(id, transition.level, transition.position);
        self.with_player(id, |player, commands, shared| player.arrive_in_level(transition, commands, shared));
        self.transmit_created(id, transition.level);
        self.enter_level(id);
        let mut announcements: Vec<Broadcast> = Vec::new();
        if let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) {
            player.finish_dimension_change((old_level, transition), commands, &mut self.shared, &self.scoreboard, &mut announcements);
        }
        self.announce(id, &announcements);
        self.place_portal_ticket(id, ticket);
        self.teleport_spectators_of(super::commands::Target::Player(id), old_level, transition, ticket);
    }

    pub(super) fn leave_level(&mut self, id: ConnectionId, level: usize) {
        let Some(player) = self.player(id) else {
            return;
        };
        let (entity, leaver) = (player.entity_id(), player.leaver(&self.scoreboard, &self.shared.settings.tracking.waypoint_style));
        self.shared.world.levels[level].chunk_map.remove_player(entity as PlayerId);
        self.with_player(id, |player, _, _| player.leave_level_chunks());
        self.forget_seen(id, level);
        self.untrack_entity(id, level, entity);
        self.leave_waypoints(id, level, leaver);
        self.update_sleepers(level);
        self.remove_menus(id, false);
    }

    pub(super) fn remove_menus(&mut self, id: ConnectionId, dropping: bool) {
        let trader = self.open_trader(id);
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.remove_menus(dropping, commands, &mut self.shared, &mut scores, &mut followups);
        }
        if let Some((level, villager)) = trader {
            self.release_trading_player(level, villager);
        }
        self.broadcast_from(id, &others);
        for followup in followups {
            self.follow_up(id, followup);
        }
    }

    fn enter_level(&mut self, id: ConnectionId) {
        self.move_chunk_tickets(id);
        self.with_player(id, |player, commands, shared| player.update_chunks(commands, shared));
        self.start_tracking(id);
        if let Some(level) = self.player(id).map(PlayListener::level_index) {
            self.update_sleepers(level);
        }
    }

    fn place_portal_ticket(&mut self, id: ConnectionId, ticket: Option<PortalTicket>) {
        let Some(ticket) = ticket else {
            return;
        };
        let Some(position) = self.player(id).map(PlayListener::position) else {
            return;
        };
        let at = ticket.at.unwrap_or(position.map(|value| value.floor() as i32));
        let chunk_map = &mut self.shared.world.levels[ticket.level].chunk_map;
        chunk_map.add_ticket_with_radius((at[0] >> 4, at[2] >> 4), KINDS.portal, PORTAL_TICKET_RADIUS);
    }
}

pub fn portal_transition(level: usize, position: [f64; 3], y_turn: f32) -> Transition {
    Transition {
        level,
        position,
        rotation: [y_turn, 0.0],
        relatives: Relatives::DELTA.union(Relatives::ROTATION),
        missing_respawn_block: false,
        arrival: Arrival::PortalSound,
    }
}
