use crate::outbox::Outbox;
use std::net::SocketAddr;

use calcite_java::uuid::uuid_to_string;
use calcite_nbt::Tag;
use calcite_protocol::{Component, play, plain_text};


use super::login::LoginListener;
use super::play::{PlayListener, Scores};
use super::{Closing, Game, Listener, SystemChat, send};
use crate::log;
use crate::messages::{Command, ConnectionId, internal_exception};

const DISCONNECTION_HANDLED_TWICE: &str = "handleDisconnection() called twice";
const UNKNOWN_DISCONNECT_PACKET: &str = "io.netty.handler.codec.EncoderException: Sending unknown packet 'clientbound/minecraft:disconnect'";

impl Game {
    pub(super) fn disconnect(&mut self, id: ConnectionId, reason: Component) {
        let log_ips = self.shared.properties.log_ips;
        let Some(peer) = self.peers.get_mut(&id).filter(|peer| peer.closing.is_none()) else {
            return;
        };
        let _ = peer.commands.send(Command::Disconnect(reason.clone()));
        if let Listener::Login(login) = &peer.listener {
            let name = login_name(login, peer.address, log_ips);
            let reason = reason.plain_text();
            log::info(&format!("Disconnecting {name}: {reason}"));
            log::info(&format!("{name} lost connection: {reason}"));
            peer.listener = Listener::Gone;
            peer.closing = Some(Closing::Handled);
        } else {
            peer.closing = Some(Closing::Kicked(reason));
        }
    }

    pub(super) fn remove_and_disconnect(&mut self, id: ConnectionId, reason: Component) {
        self.disconnect(id, reason);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Some(Closing::Kicked(reason)) = peer.closing.take()
        {
            peer.closing = Some(Closing::Removed(reason));
        }
    }

    pub(super) fn fail_packet_handling(&mut self, id: ConnectionId, exception: &str) {
        let log_ips = self.shared.properties.log_ips;
        let Some(peer) = self.peers.get_mut(&id).filter(|peer| peer.closing.is_none()) else {
            return;
        };
        log::warn(&format!("Failed to handle packet for {}
{exception}", log::loggable_address(peer.address, log_ips)));
        let reason = internal_exception(UNKNOWN_DISCONNECT_PACKET);
        let _ = peer.commands.send(Command::Disconnect(reason.clone()));
        peer.closing = Some(Closing::Kicked(reason));
    }

    pub(super) fn closed(&mut self, id: ConnectionId, reason: Component) {
        if let Some(peer) = self.peers.get_mut(&id)
            && peer.closing.is_none()
        {
            peer.closing = Some(Closing::Lost(reason));
        }
    }

    pub(super) fn finish_closing(&mut self, id: ConnectionId) {
        self.auth_left(id);
        if let Some(skins) = &mut self.skins {
            skins.forget(id);
        }
        let Some(peer) = self.peers.remove(&id) else {
            return;
        };
        peer.commands.release();
        self.joined.retain(|&other| other != id);
        match peer.closing {
            Some(Closing::Handled) => log::warn(DISCONNECTION_HANDLED_TWICE),
            Some(Closing::Kicked(reason) | Closing::Lost(reason)) => {
                self.lost_connection(id, (peer.address, peer.listener), &reason, &peer.commands, false);
            }
            Some(Closing::Removed(reason)) => {
                self.lost_connection(id, (peer.address, peer.listener), &reason, &peer.commands, true);
            }
            None => {}
        }
    }

    fn lost_connection(
        &mut self,
        id: ConnectionId,
        (address, listener): (SocketAddr, Listener),
        reason: &Component,
        commands: &Outbox,
        removed_first: bool,
    ) {
        let reason = reason.plain_text();
        let profile = match &listener {
            Listener::Configuration(configuration) => Some(configuration.profile().id),
            Listener::Play(player) => Some(player.profile.id),
            Listener::Login(_) | Listener::Gone => None,
        };
        match listener {
            Listener::Login(login) => {
                let name = login_name(&login, address, self.shared.properties.log_ips);
                log::info(&format!("{name} lost connection: {reason}"));
            }
            Listener::Configuration(configuration) => {
                let profile = configuration.profile();
                log::info(&format!(
                    "{} ({}) lost connection: {reason}",
                    profile.name,
                    uuid_to_string(profile.id)
                ));
            }
            Listener::Play(player) => {
                log::info(&format!("{} lost connection: {reason}", player.profile.name));
                self.leave(id, *player, commands, removed_first);
            }
            Listener::Gone => {}
        }
        if profile.is_some_and(|id| self.shared.players.is_owner(id)) {
            log::info("Stopping singleplayer server as player logged out");
            self.stopping = true;
        }
    }

    fn leave(&mut self, id: ConnectionId, mut player: PlayListener, commands: &Outbox, removed_first: bool) {
        self.joined.retain(|&other| other != id);
        self.filter_left(id);
        self.rebind_kill_credits(player.uuid());
        self.shared.world.loot.scores.forget_player(player.uuid());
        let left = player.left_message(&self.scoreboard);
        if !removed_first {
            self.broadcast_system_message(&left);
        }
        let mut others = Vec::new();
        player.stop_sleep_in_bed(true, None, commands, &mut self.shared);
        let attached = self.attached(&player);
        let mut scores = Scores {
            board: &mut self.scoreboard,
            to_others: &mut others,
        };
        player.leave(&self.shared, &attached, commands, &mut scores);
        self.broadcast_from(id, &others);
        self.unride_leaver(id, &mut player, commands);
        self.unload_pearls_of(player.uuid());
        self.leave_chunk_map(&player);
        self.stop_tracking(id, &player);
        self.update_sleepers(player.level_index());
        if let Some(villager) = player.open_merchant_id() {
            self.release_trading_player(player.level_index(), villager);
        }
        for stack in player.leave_menus(&mut self.shared) {
            self.drop_from_leaver(&mut player, stack);
        }
        self.send_container_sounds(player.level_index());
        self.boss_bars.player_left(id);
        let notice = crate::management::dto::player(player.profile.id, &player.profile.name);
        self.shared.notifier.notify("players/left", Some(notice));
        let removed = play::player_info_remove(&[player.profile.id]);
        self.send_to_players(&removed);
        if removed_first {
            self.broadcast_system_message(&left);
            self.send_to_players(&removed);
        }
    }

    fn send_to_players(&self, packet: &[u8]) {
        for (other, _) in self.in_game() {
            send(&self.peers[&other].commands, packet.to_vec());
        }
    }

    pub(super) fn broadcast_system_message(&self, message: &Tag) {
        log::info(&format!("System chat: {}", plain_text(message)));
        self.send_system_message(message);
    }

    pub(super) fn send_system_message(&self, message: &Tag) {
        let chat = SystemChat::new(message, false);
        for (other, listener) in self.in_game() {
            if listener.accepts_system_chat() {
                self.send_system_chat(other, &chat);
            }
        }
    }
}

fn login_name(login: &LoginListener, address: SocketAddr, log_ips: bool) -> String {
    let address = log::loggable_address(address, log_ips);
    match login.requested_name() {
        Some(name) => format!("{name} ({address})"),
        None => address,
    }
}
