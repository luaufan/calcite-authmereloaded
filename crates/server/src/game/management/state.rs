use calcite_data::game_rules;
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;
use calcite_protocol::{Component, plain_text};
use calcite_world::RuleValue;

use super::{Answer, Call, boolean};
use crate::game::Game;
use crate::game::text::Text;
use crate::management::decode::{self, Message, PlayerRef};
use crate::management::{Failure, dto};
use crate::world::ChunkSave;

const DEFAULT_KICK: &str = "multiplayer.disconnect.kicked";
const NAMESPACE: &str = "minecraft:";

fn message_tag(message: &Message) -> Option<Tag> {
    if let Some(key) = &message.translatable {
        let args = message.params.iter().flatten().map(|param| Tag::String(param.clone())).collect();
        return Some(Text::translatable(key, args).into_tag());
    }
    message.literal.as_ref().map(|literal| Text::literal(literal).into_tag())
}

fn player_ref_json(player: &PlayerRef) -> JsonElement {
    let mut members = Vec::new();
    if let Some(id) = player.id {
        members.push(("id".to_owned(), JsonElement::String(calcite_java::uuid::uuid_to_string(id))));
    }
    if let Some(name) = &player.name {
        members.push(("name".to_owned(), JsonElement::String(name.clone())));
    }
    JsonElement::Object(members)
}

fn rule_json(id: usize, value: RuleValue) -> JsonElement {
    dto::game_rule(&format!("{NAMESPACE}{}", game_rules()[id].name), value)
}

impl Game {
    pub(super) fn answer_state_method(&mut self, method: &str, call: &Call) -> Option<Answer> {
        Some(match method {
            "server/status" => {
                let online = self.online_players();
                let list: Vec<(u128, &str)> = online.iter().map(|(id, name)| (*id, name.as_str())).collect();
                Ok(dto::server_state(self.shared.ready, &list))
            }
            "server/save" => self.rpc_save(call),
            "server/stop" => {
                call.log("Halt server. WaitForShutdown: false");
                self.stopping = true;
                boolean(true)
            }
            "server/system_message" => self.rpc_system_message(call),
            "players" => Ok(self.players_json()),
            "players/kick" => self.rpc_kick(call),
            "gamerules" => {
                let rules = game_rules().iter().enumerate().filter_map(|(id, _)| Some(rule_json(id, self.shared.world.rules.get(id)?)));
                Ok(JsonElement::Array(rules.collect()))
            }
            "gamerules/update" => self.rpc_rule_update(call),
            _ => return None,
        })
    }

    fn rpc_save(&mut self, call: &Call) -> Answer {
        let flush = call.param(calcite_codec::json::boolean)?;
        call.log(&format!("Save everything. SuppressLogs: true, flush: {flush}, force: true"));
        self.save_everything(if flush { ChunkSave::Flush } else { ChunkSave::Autosave }, true, true);
        boolean(true)
    }

    fn rpc_system_message(&mut self, call: &Call) -> Answer {
        let request = call.param(decode::system_message)?;
        let Some(message) = message_tag(&request.message) else {
            return boolean(false);
        };
        let chat = crate::game::SystemChat::new(&message, request.overlay);
        match &request.receivers {
            Some(receivers) if receivers.is_empty() => return boolean(false),
            Some(receivers) => {
                for receiver in receivers {
                    if let Some(id) = self.online_player(receiver) {
                        self.send_system_chat(id, &chat);
                    }
                }
            }
            None => {
                call.log(&format!("Broadcast system message (overlay: {}): '{}'", request.overlay, plain_text(&message)));
                let targets: Vec<_> = self.in_game().map(|(id, _)| id).collect();
                for id in targets {
                    self.send_system_chat(id, &chat);
                }
            }
        }
        boolean(true)
    }

    fn rpc_kick(&mut self, call: &Call) -> Answer {
        let requests = call.param(|input| calcite_codec::json::list(input, decode::kick))?;
        let mut kicked = Vec::new();
        for request in requests {
            let target = match (&request.player.id, &request.player.name) {
                (Some(id), _) => self.connection_of(*id),
                (None, Some(name)) => self.connection_named(name),
                (None, None) => None,
            };
            let Some(target) = target else {
                continue;
            };
            let name = self.player(target).map(|player| player.profile.name.clone()).unwrap_or_default();
            call.log(&format!("Remove player '{name}'"));
            let reason = request.message.as_ref().and_then(message_tag).unwrap_or_else(|| Text::translatable(DEFAULT_KICK, Vec::new()).into_tag());
            self.remove_and_disconnect(target, Component::Tag(reason));
            self.finish_closing(target);
            kicked.push(player_ref_json(&request.player));
        }
        Ok(JsonElement::Array(kicked))
    }

    fn rpc_rule_update(&mut self, call: &Call) -> Answer {
        let (id, value) = call.param(decode::rule_update)?;
        let rule = &game_rules()[id];
        let Some(old) = self.shared.world.rules.get(id).filter(|_| rule.enabled) else {
            crate::log::warn(&format!("Tried to set invalid game rule '{NAMESPACE}{}' to value '{}'", rule.name, value.serialize()));
            return Err(Failure::Internal(None));
        };
        self.set_game_rule(id, value);
        call.log(&format!("Game rule '{}' updated from '{}' to '{}'", rule.name, old.serialize(), value.serialize()));
        Ok(rule_json(id, value))
    }
}
