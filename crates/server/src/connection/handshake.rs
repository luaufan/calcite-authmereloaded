use calcite_data::{PROTOCOL_VERSION, VERSION_NAME};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::{Component, login, status};

use super::login::LoginState;
use super::{Connection, Flow, Phase};
use crate::messages::Event;

const FIRST_MODERN_PROTOCOL: i32 = 754;

impl Connection<'_> {
    pub(super) fn receive_handshake(&mut self, packet: &[u8]) -> Flow {
        match Intention::decode(packet) {
            Ok(intention) => self.begin(&intention),
            Err(_) => Flow::Close,
        }
    }

    pub(super) fn receive_status(&mut self, packet: &[u8], requested: bool) -> Flow {
        match status::Serverbound::decode(packet) {
            Ok(status::Serverbound::StatusRequest) if !requested => {
                self.phase = Phase::Status { requested: true };
                match &self.state.replies.current().status {
                    Some(reply) => {
                        self.out.bytes.extend_from_slice(reply);
                        Flow::Continue
                    }
                    None => Flow::Close,
                }
            }
            Ok(status::Serverbound::PingRequest(time)) => {
                self.send(&status::pong_response(time));
                Flow::Close
            }
            _ => Flow::Close,
        }
    }

    fn accepts(&self, intention: &Intention) -> bool {
        self.state.accepts_connection(Some(&intention.host)).unwrap_or(false)
    }

    fn begin(&mut self, intention: &Intention) -> Flow {
        if !self.accepts(intention) {
            return Flow::Close;
        }
        match intention.intent {
            Intent::Status if self.state.live.replies_to_status() => {
                self.phase = Phase::Status { requested: false };
                Flow::Continue
            }
            Intent::Status => Flow::Close,
            Intent::Transfer if !self.state.live.accepts_transfers() => {
                self.refuse("multiplayer.disconnect.transfers_disabled", Vec::new())
            }
            Intent::Login | Intent::Transfer => {
                let version = intention.protocol_version;
                if version == PROTOCOL_VERSION {
                    return self.start_login(intention.intent == Intent::Transfer);
                }
                let key = if version < FIRST_MODERN_PROTOCOL {
                    "multiplayer.disconnect.outdated_client"
                } else {
                    "multiplayer.disconnect.incompatible"
                };
                self.refuse(key, vec![Component::Text(VERSION_NAME.to_owned())])
            }
        }
    }

    fn start_login(&mut self, transferred: bool) -> Flow {
        self.phase = Phase::Login(LoginState::Hello);
        let Some(commands) = self.commands.clone() else {
            return Flow::Close;
        };
        self.joined = true;
        self.notify(Event::LoginStarted {
            id: self.id,
            address: self.address,
            commands,
            link: std::sync::Arc::clone(&self.link),
            transferred,
        })
    }

    fn refuse(&mut self, key: &'static str, args: Vec<Component>) -> Flow {
        let reason = Component::translatable(key, args);
        self.send(&login::login_disconnect(&reason).expect("refusal reasons are short"));
        Flow::Close
    }
}
