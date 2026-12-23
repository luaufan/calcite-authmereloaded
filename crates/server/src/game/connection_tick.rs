use std::sync::Arc;

use calcite_protocol::Component;

use super::entities::pushing::Pushee;
use super::entities::{Hearer, Outlets, Reach, Rival};
use crate::physics::Aabb;
use super::login::Verification;
use super::play::{MapCarrier, PlayListener, Scores, Stage, StoreFacts};
use super::sleepers::Dormitory;
use super::{Game, Listener, Peer, translatable};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn tick_connections(&mut self, now: u64) {
        let mut ids: Vec<ConnectionId> = self.peers.keys().copied().collect();
        ids.sort_unstable();
        let outlets: Outlets = self.peers.iter().map(|(id, peer)| (*id, peer.commands.clone())).collect();
        let hearers: Vec<Hearer> = self
            .in_game()
            .map(|(id, player)| Hearer {
                id,
                entity_id: player.entity_id(),
                level: player.level_index(),
                position: player.position(),
                accepts_chat: player.accepts_system_chat(),
            })
            .collect();
        let mut carriers: Vec<MapCarrier> = self.in_game().map(|(_, player)| player.map_carrier()).collect();
        let online: Vec<u128> = self.in_game().map(|(_, player)| player.uuid()).collect();
        let mut announcements = Vec::new();
        let paused = self.shared.host_paused();
        'peers: for id in ids {
            self.recompute_every_reshaped_path();
            self.sync_vehicle_movement(id);
            let mut sleeper = self
                .player(id)
                .filter(|player| player.is_sleeping())
                .map(|player| (player.level_index(), self.roommates(id, player.level_index())));
            let Some(peer) = self.peers.get_mut(&id) else {
                continue;
            };
            if peer.closing.is_none()
                && let Some(reason) = peer.link.closed()
            {
                peer.closing = Some(super::Closing::Lost(reason));
            }
            if peer.closing.is_some() {
                self.finish_closing(id);
                continue;
            }
            let mut packets = Vec::new();
            let mut others = Vec::new();
            let mut suggestions = None;
            let mut playing = false;
            let mut followups = Vec::new();
            let reason = match &mut peer.listener {
                Listener::Login(_) => self.tick_login(id),
                Listener::Configuration(configuration) => {
                    configuration.tick(now, &peer.commands, &mut self.shared)
                }
                Listener::Play(player) if paused => {
                    let reason = player.tick_paused(now, &peer.commands, &mut self.shared);
                    suggestions = player.take_ready_suggestions();
                    reason
                }
                Listener::Play(player) => {
                    let mut dormitory = sleeper.take().map(|(level, mates)| Dormitory::new(&mut self.sleep_status[level], mates));
                    player.begin_tick(&peer.commands, &mut self.shared, dormitory.as_mut());
                    playing = true;
                    None
                }
                Listener::Gone => None,
            };
            if playing {
                let Some(mut prepared) = self.prepare_player_tick(id) else {
                    continue;
                };
                let mut stage = Stage::Start;
                let halfway = loop {
                    let starting = matches!(stage, Stage::Start);
                    let next = {
                        let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
                        let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) else {
                            continue 'peers;
                        };
                        let mut reach = Reach {
                            obstacles: &prepared.obstacles,
                            rivals: &prepared.rivals,
                            pushees: &prepared.pushees,
                            entities: &mut self.entities[prepared.level],
                            sight: &mut self.sights[prepared.level],
                            outlets: &outlets,
                            hearers: &hearers,
                            carriers: &carriers,
                            online: &online,
                        };
                        player.tick_stage(stage, commands, &mut self.shared, &mut packets, &mut scores, &mut reach)
                    };
                    self.add_all_worldgen_entities();
                    match next {
                        Stage::Inside(halfway) => break halfway,
                        Stage::Used(_) | Stage::Paused(_) => {
                            if let Some(player) = self.player_mut(id) {
                                player.set_view_pickables(Vec::new());
                            }
                            self.kinetic_charge(id);
                            self.send_level_events(prepared.level);
                        }
                        Stage::Rechecked(_) => {
                            if self.player(id).is_some_and(|player| player.lost_bed(&self.shared)) {
                                self.end_sleep(id, true, false);
                            }
                        }
                        Stage::Start | Stage::Ticked(_) | Stage::Placed(_) | Stage::Equipped(_) => self.flush_enchanted(id),
                    }
                    let used = match self.peers.get_mut(&id) {
                        Some(Peer { listener: Listener::Play(player), .. }) if starting && matches!(next, Stage::Ticked(_)) => player.handle_portal(&self.shared),
                        _ => None,
                    };
                    if let Some(used) = used {
                        self.use_portal(id, used);
                        let Some(moved) = self.prepare_player_tick(id) else {
                            continue 'peers;
                        };
                        prepared = moved;
                    }
                    stage = next;
                };
                let level = prepared.level;
                let obstacles = prepared.obstacles;
                let rivals = prepared.rivals;
                let pushees = prepared.pushees;
                if let Some(player) = self.player_mut(id) {
                    player.set_store_facts(StoreFacts::default());
                }
                if self.player_mut(id).is_some_and(PlayListener::take_credits_due) {
                    self.show_end_credits(id);
                }
                for outcome in self.player_mut(id).map(PlayListener::take_inside_outcomes).unwrap_or_default() {
                    self.apply_inside_outcome(level, None, outcome);
                }
                let colliders = self.player_colliders(id, None);
                if let Some(player) = self.player_mut(id) {
                    player.set_colliders(colliders);
                }
                let trader = self.refresh_viewed_trader(id);
                let mut scores = Scores {
                    board: &mut self.scoreboard,
                    to_others: &mut others,
                };
                let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) else {
                    continue;
                };
                let mut reach = Reach {
                    obstacles: &obstacles,
                    rivals: &rivals,
                    pushees: &pushees,
                    entities: &mut self.entities[level],
                    sight: &mut self.sights[level],
                    outlets: &outlets,
                    hearers: &hearers,
                    carriers: &carriers,
                    online: &online,
                };
                let reason = player.tick_connection((now, halfway), commands, &mut self.shared, (&mut packets, &mut followups), &mut scores, &mut reach);
                player.set_colliders(Vec::new());
                carriers.retain(|carrier| carrier.entity_id() != player.entity_id());
                carriers.extend(reason.is_none().then(|| player.map_carrier()));
                suggestions = player.take_ready_suggestions();
                let gateways = player.take_entered_gateways();
                for (gateway, cursor) in gateways {
                    self.shared.world.levels[level].trigger_gateway_cooldown(gateway, cursor);
                }
                self.sync_viewed_trader(id, trader);
                if let Some(reason) = reason {
                    announcements.push((id, packets));
                    self.flush_signals(id);
                    self.broadcast_from(id, &others);
                    for followup in followups {
                        self.follow_up(id, followup);
                    }
                    self.disconnect(id, reason);
                    continue;
                }
            }
            announcements.push((id, packets));
            self.flush_signals(id);
            self.broadcast_from(id, &others);
            for followup in followups {
                self.follow_up(id, followup);
            }
            if let Some(request) = suggestions {
                self.answer_request(id, &request);
            }
            if let Some(reason) = reason {
                self.disconnect(id, reason);
            }
            self.tick_rate_limit(id);
        }
        self.recompute_every_reshaped_path();
        for (origin, packets) in announcements {
            self.announce(origin, &packets);
        }
    }

    fn tick_login(&mut self, id: ConnectionId) -> Option<Component> {
        let in_game: Vec<u128> = self.in_game().map(|(_, player)| player.profile.id).collect();
        let peer = self.peers.get_mut(&id)?;
        let Listener::Login(login) = &mut peer.listener else {
            return None;
        };
        match login.check(peer.address, &in_game, &peer.commands, &mut self.shared) {
            Verification::Refused(reason) => return Some(reason),
            Verification::Failed(exception) => {
                self.fail_packet_handling(id, exception);
                return None;
            }
            Verification::Accepted(profile_id) => {
                let replaced = self.disconnect_players_with_profile(profile_id);
                let peer = self.peers.get_mut(&id)?;
                if let Listener::Login(login) = &mut peer.listener {
                    if replaced {
                        login.wait_for_duplicates();
                    } else {
                        login.finish(&peer.commands, &mut self.shared);
                    }
                }
            }
            Verification::Unchanged => {}
        }
        let duplicate_left = match &self.peers.get(&id)?.listener {
            Listener::Login(login) => login
                .waiting_for()
                .is_some_and(|profile_id| !self.in_world(profile_id)),
            _ => false,
        };
        let peer = self.peers.get_mut(&id)?;
        let Listener::Login(login) = &mut peer.listener else {
            return None;
        };
        if duplicate_left {
            login.finish(&peer.commands, &mut self.shared);
        }
        login.count_tick(&self.shared)
    }

    fn disconnect_players_with_profile(&mut self, profile_id: u128) -> bool {
        let duplicates: Vec<ConnectionId> = self
            .in_game()
            .filter(|(_, player)| player.profile.id == profile_id)
            .map(|(id, _)| id)
            .collect();
        for &duplicate in &duplicates {
            self.disconnect(duplicate, translatable("multiplayer.disconnect.duplicate_login"));
        }
        !duplicates.is_empty()
    }

    fn in_world(&self, profile_id: u128) -> bool {
        self.in_game().any(|(_, player)| player.profile.id == profile_id)
    }

    fn prepare_player_tick(&mut self, id: ConnectionId) -> Option<PlayerTickSetup> {
        let level = self.player(id).map(PlayListener::level_index)?;
        let obstacles = self.disk_obstacles(id);
        let rivals = self.spin_rivals(id);
        let pickables = self.brush_pickables(id);
        let attackers = self.attackers(id);
        if let Some(player) = self.player_mut(id) {
            player.set_attackers(attackers);
        }
        let pushees = self.cached_player_pushees(level);
        let colliders = self.player_colliders(id, None);
        let brushing = self.player(id).is_some_and(|player| player.is_using_item() && player.holds_brush());
        let store_facts = self.store_facts(id, None, brushing);
        if let Some(player) = self.player_mut(id) {
            player.set_colliders(colliders);
            player.set_store_facts(store_facts);
            player.set_view_pickables(pickables);
        }
        Some(PlayerTickSetup { level, obstacles, rivals, pushees })
    }
}

struct PlayerTickSetup {
    level: usize,
    obstacles: Vec<Aabb>,
    rivals: Vec<Rival>,
    pushees: Arc<Vec<Pushee>>,
}
