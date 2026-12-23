use crate::outbox::Outbox;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use crate::clock::Moment;

use calcite_java::uuid::name_uuid_from_bytes;
use calcite_protocol::{Component, Property};
use calcite_protocol::configuration::Serverbound;
use calcite_protocol::play;

use tokio::sync::oneshot;

use crate::wake::Wake;

pub type ConnectionId = u64;

const MAX_NAME_LENGTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: u128,
    pub name: String,
    pub properties: Vec<Property>,
}

impl Profile {
    pub fn offline(name: String) -> Profile {
        Profile {
            id: name_uuid_from_bytes(format!("OfflinePlayer:{name}").as_bytes()),
            name,
            properties: Vec::new(),
        }
    }
}

pub fn valid_player_name(name: &str) -> bool {
    let mut units = name.encode_utf16();
    units.clone().count() <= MAX_NAME_LENGTH && units.all(|unit| (33..127).contains(&unit))
}

pub fn requested_compression(threshold: i32) -> Option<usize> {
    usize::try_from(threshold).ok()
}

pub fn internal_exception(message: &str) -> Component {
    Component::translatable(
        "disconnect.genericReason",
        vec![Component::Text(format!("Internal Exception: {message}"))],
    )
}

pub fn packet_error() -> Component {
    Component::translatable("disconnect.packetError", Vec::new())
}

pub fn undelivered(fallback: &str, exception: &str) -> String {
    format!("Failed to deliver packet, sending fallback {fallback}
{exception}")
}

pub struct Fallback {
    pub name: &'static str,
    pub packet: Vec<u8>,
}

pub enum Command {
    Send(Vec<u8>),
    SendOr(Vec<u8>, Fallback),
    Skip(&'static str, Option<Vec<u8>>),
    SendShared(Arc<SharedPacket>),
    ApplyEncryption(Profile),
    FinishLogin(Vec<u8>),
    Disconnect(Component),
    Reserved(oneshot::Receiver<Vec<Vec<u8>>>),
}

pub struct SharedPacket {
    bytes: Box<[u8]>,
    encoded: std::sync::OnceLock<(usize, Box<[u8]>)>,
}

impl SharedPacket {
    pub fn new(bytes: impl Into<Box<[u8]>>) -> Arc<SharedPacket> {
        Arc::new(SharedPacket { bytes: bytes.into(), encoded: std::sync::OnceLock::new() })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn encoded(&self, threshold: usize, encode: impl FnOnce(&[u8]) -> Box<[u8]>) -> Option<&[u8]> {
        let (cached_at, encoded) = self.encoded.get_or_init(|| (threshold, encode(&self.bytes)));
        (*cached_at == threshold).then_some(&**encoded)
    }

    pub fn body(&self) -> &[u8] {
        self.encoded.get().map_or(&self.bytes, |(_, encoded)| encoded)
    }
}

const AVERAGE_WEIGHT: f32 = 0.75;
pub const EXCEEDED_RATE: &str = "disconnect.exceeded_packet_rate";

#[derive(Default)]
pub struct Link {
    closed: std::sync::Mutex<Option<Component>>,
    received: std::sync::atomic::AtomicU32,
    average: std::sync::atomic::AtomicU32,
}

impl Link {
    pub fn count_received(&self) {
        self.received.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn over_rate_limit(&self, limit: i32) -> bool {
        let received = self.received.swap(0, std::sync::atomic::Ordering::Relaxed) as f32;
        let previous = f32::from_bits(self.average.load(std::sync::atomic::Ordering::Relaxed));
        let average = received + AVERAGE_WEIGHT * (previous - received);
        self.average.store(average.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let over = limit > 0 && average > limit as f32;
        if over {
            crate::log::warn(&format!("Player exceeded rate-limit (sent {} packets per second)", calcite_java::float_to_string(average)));
        }
        over
    }

    pub fn close(&self, reason: Component) {
        *self.closed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reason);
    }

    pub fn closed(&self) -> Option<Component> {
        self.closed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

pub enum Event {
    LoginStarted {
        id: ConnectionId,
        address: SocketAddr,
        commands: Outbox,
        link: Arc<Link>,
        transferred: bool,
    },
    Hello {
        id: ConnectionId,
        name: String,
    },
    Verified {
        id: ConnectionId,
        profile: Profile,
    },
    ConfigurationStarted {
        id: ConnectionId,
        at: Moment,
    },
    Configuration {
        id: ConnectionId,
        packet: Serverbound,
    },
    Play {
        id: ConnectionId,
        packet: play::Serverbound,
    },
    Closed {
        id: ConnectionId,
        reason: Component,
    },
    AuthResolved {
        request: u64,
        id: ConnectionId,
        outcome: AuthOutcome,
    },
    SkinResolved {
        request: u64,
        id: ConnectionId,
        profile: Option<Profile>,
    },
    Console(String),
    Control(crate::embedded::Control),
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    ConsoleSuggestions(String),
    Rcon(RconRequest),
    Management(crate::management::ManagementRequest),
    ProfileFetched {
        request: u64,
        profile: Option<Profile>,
    },
    ProfileNamed {
        request: u64,
        found: Option<Profile>,
        expired: bool,
    },
    TextFiltered {
        ticket: u64,
        texts: Vec<crate::text_filter::FilteredText>,
    },
    Stop,
}

/// The answer of a background AuthMe password check, sent back to the game thread.
#[derive(Debug, Clone)]
pub enum AuthOutcome {
    LoggedIn,
    Registered(String),
    Changed(String),
    Removed,
    TooShort,
    Wrong,
}

pub struct RconRequest {
    pub command: String,
    pub reply: std::sync::mpsc::Sender<String>,
}

pub struct GameStopped;

#[derive(Clone)]
pub struct EventSender {
    sender: Sender<Event>,
    wake: Wake,
}

impl EventSender {
    pub fn new(sender: Sender<Event>, wake: Wake) -> EventSender {
        EventSender { sender, wake }
    }

    pub fn send(&self, event: Event) -> Result<(), GameStopped> {
        self.sender.send(event).map_err(|_| GameStopped)?;
        self.wake.wake();
        Ok(())
    }
}
