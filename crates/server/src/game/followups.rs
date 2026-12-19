use std::rc::Rc;

use super::filtering::Chained;
use super::commands::CommandSource;
use super::entities::Dropped;
use super::play::{Broadcast, Followup, Outgoing, PlayListener, Spam, SuggestionRequest};
use super::{Game, Listener, send, translatable};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn follow_up(&mut self, origin: ConnectionId, followup: Followup) {
        match followup {
            Followup::Packet(packet) => {
                for (other, _) in self.in_game() {
                    send(&self.peers[&other].commands, packet.clone());
                }
            }
            Followup::Chat(message) => {
                let content = message.content.clone();
                self.chain_chat(origin, Chained::Chat(message), Some(content));
            }
            Followup::Chained => self.run_chained(origin),
            Followup::InitializeChat(session) => self.chain_task(origin, Chained::InitializeChat(session)),
            Followup::Filter { texts, awaited } => self.filter_texts(origin, texts, awaited),
            Followup::Command(command) => {
                if let Some(source) = self.player_source(origin) {
                    self.perform_unsigned_player_command(origin, source, &command);
                    self.detect_spam(origin, Spam::Command);
                }
            }
            Followup::SignedCommand(request) => {
                if let Some(source) = self.player_source(origin) {
                    self.perform_signed_player_command(origin, source, &request);
                    self.detect_spam(origin, Spam::Command);
                }
            }
            Followup::ChangeGameMode(mode) => self.request_game_mode(origin, mode),
            Followup::ChangeDifficulty(difficulty) => self.request_difficulty(origin, difficulty),
            Followup::LockDifficulty(locked) => self.request_difficulty_lock(origin, locked),
            Followup::BlockEntityTagQuery { transaction, pos } => self.query_block_entity_tag(origin, transaction, pos),
            Followup::EntityTagQuery { transaction, entity } => self.query_entity_tag(origin, transaction, entity),
            Followup::SetGameRules(entries) => self.request_game_rules(origin, &entries),
            Followup::PickEntity { id, include_data } => self.pick_entity(origin, id, include_data),
            Followup::EditJigsaw(edit) => self.edit_jigsaw(origin, *edit),
            Followup::GenerateJigsaw(generate) => self.generate_jigsaw(origin, generate),
            Followup::EditTestBlock { pos, mode, message } => self.edit_test_block(origin, pos, mode, message),
            Followup::EditBook { slot, pages, title } => {
                if let Some(player) = self.player_mut(origin) {
                    player.edit_book(slot, pages, title);
                }
            }
            Followup::Suggestions => {
                if let Some(request) = self.player_mut(origin).and_then(PlayListener::take_scheduled_suggestions) {
                    self.answer_request(origin, &request);
                }
            }
            Followup::Announce(broadcasts) => self.announce(origin, &broadcasts),
            Followup::MountGear(changes) => self.apply_mount_gear(origin, changes),
            Followup::Replay(outgoing) => {
                for item in outgoing {
                    match item {
                        Outgoing::Command(command) => {
                            if let Some(peer) = self.peers.get(&origin) {
                                let _ = peer.commands.send(command);
                            }
                        }
                        Outgoing::Drop(drop) => {
                            let thrown = Dropped::Thrown {
                                delta: drop.delta,
                                from_hand: drop.from_hand,
                            };
                            self.drop_from_player(origin, drop.stack, thrown);
                        }
                        Outgoing::Experience(experience) => {
                            if let Some(level) = self.player(origin).map(|player| player.level_index()) {
                                self.pop_recipe_experience(level, experience.position, experience.count, experience.experience);
                            }
                        }
                    }
                }
            }
            Followup::UseItemOn { request, now } => self.use_item_on(origin, &request, now),
            Followup::DigStart(dig) => self.hit_block_then_dig(origin, &dig),
            Followup::UseItem { request, now } => self.use_item(origin, &request, now),
            Followup::PickBlock(pos, include_data) => self.pick_block(origin, pos, include_data),
            Followup::Respawn { now } => self.respawn(origin, now),
            Followup::Attack(target) => self.attack(origin, target),
            Followup::Interact(request) => self.interact_with_entity(origin, &request),
            Followup::MoveVehicle { request, now } => self.move_vehicle(origin, &request, now),
            Followup::Paddle(paddles) => self.paddle(origin, paddles),
            Followup::Spectate(entity) => self.spectate_entity(origin, entity),
            Followup::TeleportToEntity(uuid) => self.teleport_to_entity(origin, uuid),
            Followup::Reel { hook, slot } => self.reel(origin, hook, slot),
            Followup::BottleBreath { cloud, used } => self.bottle_breath(origin, cloud, &used),
            Followup::EditCommandCart { entity, command, track_output } => self.edit_command_cart(origin, entity, &command, track_output),
            Followup::EditStructureBlock(edit) => self.edit_structure_block(origin, &edit),
            Followup::TestInstanceAction(action) => self.handle_test_instance_action(origin, &action),
        }
    }

    pub(super) fn answer_request(&mut self, origin: ConnectionId, request: &SuggestionRequest) {
        if let Some(source) = self.player_source(origin) {
            self.answer_suggestions(origin, request.id, &request.command, source);
        }
    }

    pub(super) fn player_source(&self, id: ConnectionId) -> Option<Rc<CommandSource>> {
        let player = self.player(id)?;
        let permission = self.shared.players.op_level(player.profile.id);
        Some(Rc::new(CommandSource::player(id, player, &self.shared, permission)))
    }

    pub(super) fn detect_spam(&mut self, id: ConnectionId, spam: Spam) {
        let threshold = match spam {
            Spam::Chat => self.shared.properties.chat_spam_threshold_seconds,
            Spam::Command => self.shared.properties.command_spam_threshold_seconds,
        };
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        let profile = player.profile.id;
        if player.spam_exceeded(spam, threshold) && !self.shared.players.is_op(profile) && !self.shared.players.is_owner(profile) {
            self.disconnect(id, translatable("disconnect.spam"));
        }
    }

    pub(in crate::game) fn broadcast_from(&self, origin: ConnectionId, packets: &[Vec<u8>]) {
        for (id, _) in self.in_game() {
            if id != origin {
                for packet in packets {
                    send(&self.peers[&id].commands, packet.clone());
                }
            }
        }
    }

    pub(super) fn announce(&self, origin: ConnectionId, broadcasts: &[Broadcast]) {
        for broadcast in broadcasts {
            match broadcast {
                Broadcast::Chat(chat) => {
                    for (id, player) in self.in_game() {
                        if id != origin && player.accepts_system_chat() {
                            let _ = self.peers[&id].commands.send(chat.command(true));
                        }
                    }
                }
                Broadcast::Sound(sound) => self.send_sound(sound, Some(origin)),
            }
        }
    }
}
