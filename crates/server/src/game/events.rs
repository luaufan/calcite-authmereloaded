use crate::clock::Moment;

use calcite_protocol::play::Serverbound;

use super::configuration::{ConfigurationListener, Reply};
use super::login::LoginListener;
use super::play::{self, Handled, PlayListener, StoreFacts, packet_report};
use super::{Game, Listener, Peer};
use crate::messages::{Event, packet_error};
use crate::uncaught::suppressing;
use calcite_loot::Escaped;

impl Game {
    pub(super) fn receive_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            if self.handled_on_arrival(&event) {
                self.handle(event);
                self.recompute_every_reshaped_path();
            } else {
                self.queued.push_back(event);
            }
        }
    }

    pub(super) fn process_queued_packets(&mut self) {
        self.receive_events();
        while let Some(event) = self.queued.pop_front() {
            self.handle(event);
            self.recompute_every_reshaped_path();
        }
    }

    fn handled_on_arrival(&self, event: &Event) -> bool {
        if matches!(
            event,
            Event::ProfileFetched { .. }
                | Event::ProfileNamed { .. }
                | Event::AuthResolved { .. }
                | Event::SkinResolved { .. }
        ) {
            return true;
        }
        let Event::Play { id, packet } = event else {
            return false;
        };
        let playing = self.peers.get(id).is_some_and(|peer| matches!(peer.listener, Listener::Play(_)));
        playing
            && matches!(
                packet,
                Serverbound::KeepAlive(_)
                    | Serverbound::Chat(_)
                    | Serverbound::ChatAck(_)
                    | Serverbound::ChatCommand(_)
                    | Serverbound::ChatCommandSigned(_)
                    | Serverbound::CommandSuggestion { .. }
                    | Serverbound::UnreadCommandSuggestion
            )
    }

    fn handle(&mut self, event: Event) {
        let now = self.shared.millis(Moment::now());
        match event {
            Event::LoginStarted {
                id,
                address,
                commands,
                link,
                transferred,
            } => {
                self.peers.insert(
                    id,
                    Peer {
                        address,
                        transferred,
                        commands,
                        link,
                        rate: Default::default(),
                        listener: Listener::Login(LoginListener::default()),
                        closing: None,
                        stamp: 0,
                    },
                );
            }
            Event::Hello { id, name } => {
                if let Some(Peer {
                    listener: Listener::Login(login),
                    ..
                }) = self.peers.get_mut(&id)
                {
                    login.request(name);
                }
            }
            Event::Verified { id, profile } => {
                if let Some(Peer {
                    listener: Listener::Login(login),
                    ..
                }) = self.peers.get_mut(&id)
                {
                    login.verify(profile);
                }
            }
            Event::ConfigurationStarted { id, at } => {
                let Some(peer) = self.peers.get_mut(&id) else {
                    return;
                };
                if let Listener::Login(login) = &peer.listener
                    && let Some(profile) = login.profile()
                {
                    let started = self.shared.millis(at);
                    let optional = (!self.shared.code_of_conduct.is_empty(), self.shared.properties.server_pack.is_some());
                    peer.listener = Listener::Configuration(Box::new(ConfigurationListener::new(
                        profile.clone(),
                        started,
                        optional,
                    )));
                }
            }
            Event::Configuration { id, packet } => {
                let Some(peer) = self.peers.get_mut(&id).filter(|peer| peer.closing.is_none()) else {
                    return;
                };
                let Listener::Configuration(configuration) = &mut peer.listener else {
                    return;
                };
                match configuration.handle(packet, now, &peer.commands, &mut self.shared) {
                    Reply::Nothing => {}
                    Reply::Disconnect(reason) => self.disconnect(id, reason),
                    Reply::Join(joining) => self.join(id, *joining, now),
                }
            }
            Event::Play { id, packet } => {
                if self.auth_gates(id) && !allowed_while_unauthenticated(&packet) {
                    // AuthMe-style login: everything but chatting, commands and keep-alives waits
                    // until the player logs in.
                    return;
                }
                self.sync_vehicle_movement(id);
                let obstacles = self.disk_obstacles(id);
                let colliders = match &packet {
                    Serverbound::MovePlayer(request) => self.player_colliders(id, request.position),
                    _ => Vec::new(),
                };
                self.refresh_viewed_mount(id);
                let trader = self.refresh_viewed_trader(id);
                let turned = match &packet {
                    Serverbound::MovePlayer(request) => request.rotation,
                    _ => None,
                };
                let store_facts = self.store_facts(id, turned, false);
                let Some(peer) = self.peers.get_mut(&id).filter(|peer| peer.closing.is_none()) else {
                    return;
                };
                let Listener::Play(player) = &mut peer.listener else {
                    return;
                };
                player.set_colliders(colliders);
                player.set_store_facts(store_facts);
                let mut followups = Vec::new();
                let mut others = Vec::new();
                let mut scores = play::Scores {
                    board: &mut self.scoreboard,
                    to_others: &mut others,
                };
                let name = packet_report::describe(&packet);
                let handled = suppressing(|| player.handle(packet, now, &peer.commands, &mut self.shared, &mut followups, (&mut scores, &obstacles)));
                let mut failed = false;
                let handled = handled.unwrap_or_else(|Escaped(exception)| {
                    packet_report::suppress_error(&name, &exception);
                    followups.clear();
                    failed = true;
                    Handled::Done
                });
                player.set_colliders(Vec::new());
                player.set_store_facts(StoreFacts::default());
                match handled {
                    Handled::Moved(delta) => self.player_moved(id, delta, &mut others),
                    Handled::Done | Handled::Kicked(_) => self.flush_signals(id),
                }
                self.sync_viewed_chest(id);
                self.sync_viewed_mount(id);
                self.sync_viewed_trader(id, trader);
                self.broadcast_from(id, &others);
                for followup in followups {
                    if followup.is_server_task() {
                        self.submit_task(id, followup);
                    } else if let Err(Escaped(exception)) = suppressing(|| self.follow_up(id, followup)) {
                        packet_report::suppress_error(&name, &exception);
                        failed = true;
                        break;
                    }
                }
                let failed = failed || self.player_mut(id).is_some_and(PlayListener::take_packet_failure);
                if let Handled::Kicked(reason) = handled {
                    self.disconnect(id, reason);
                } else if failed {
                    self.disconnect(id, packet_error());
                }
            }
            Event::Closed { id, reason } => self.closed(id, reason),
            Event::AuthResolved { request, id, outcome } => self.auth_resolved(request, id, outcome),
            Event::SkinResolved { request, id, profile } => self.skins_resolved(request, id, profile),
            Event::Console(line) => {
                self.console_input.push(line);
            }
            Event::Control(control) => self.control(control),
            Event::ConsoleSuggestions(command) => self.suggest_for_console(&command),
            Event::Rcon(request) => self.submit_rcon(request),
            Event::Management(request) => self.submit_management(request),
            Event::ProfileFetched { request, profile } => self.profile_fetched(request, profile),
            Event::ProfileNamed { request, found, expired } => self.profile_named(request, found, expired),
            Event::TextFiltered { ticket, texts } => self.text_filtered(ticket, texts),
            Event::Stop => self.stopping = true,
        }
    }
}

/// The packets an unauthenticated player still gets: keep-alives so the connection stays open,
/// chunk-batch acknowledgements so chunk streaming does not deadlock before login, chat session
/// bookkeeping, and commands, so /login and /register reach the server.
fn allowed_while_unauthenticated(packet: &Serverbound) -> bool {
    matches!(
        packet,
        Serverbound::KeepAlive(_)
            | Serverbound::ChunkBatchReceived(_)
            | Serverbound::ClientInformation(_)
            | Serverbound::ClientTickEnd
            | Serverbound::PlayerLoaded
            | Serverbound::ChatAck(_)
            | Serverbound::ChatSessionUpdate(_)
            | Serverbound::ChatCommand(_)
            | Serverbound::ChatCommandSigned(_)
            | Serverbound::CommandSuggestion { .. }
            | Serverbound::UnreadCommandSuggestion
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_batch_ack_allowed_while_unauthenticated() {
        assert!(allowed_while_unauthenticated(&Serverbound::ChunkBatchReceived(64.0)));
    }
}
