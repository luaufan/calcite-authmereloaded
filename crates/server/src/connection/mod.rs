mod authenticator;
mod configuration;
mod handshake;
mod login;
mod outgoing;
mod play;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use calcite_protocol::crypto::Cipher;
use calcite_protocol::legacy::{self, LegacyPing};
use calcite_protocol::{Component, Compressor, Decompressor, MAX_UNCOMPRESSED, frame_header_into, frame_into, frame_too_large, frame_uncompressed_into, split_frame};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};

use crate::log;
use crate::messages::{Command, ConnectionId, EXCEEDED_RATE, Event, Link, SharedPacket, internal_exception};
use crate::network::NetworkState;
use crate::outbox::Outbox;
use login::LoginState;
use outgoing::Outgoing;

const RATE_PERIOD: std::time::Duration = std::time::Duration::from_secs(1);
const KEPT_CAPACITY: usize = 16 * 1024;
const SENT_IN_PLACE: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Close,
}

fn closed_by_client() -> Component {
    Component::translatable("multiplayer.disconnect.generic", Vec::new())
}

enum Phase {
    Handshake,
    Status { requested: bool },
    Login(LoginState),
    Configuration,
    Play,
}

struct PendingEncryption {
    keys: calcite_protocol::session_keys::SessionKeys,
    ivs: calcite_protocol::session_keys::StreamIvs,
    profile: Option<crate::messages::Profile>,
}

struct Compression {
    threshold: usize,
    compressor: Compressor,
    decompressor: Decompressor,
}

struct Connection<'a> {
    id: ConnectionId,
    address: SocketAddr,
    state: &'a NetworkState,
    phase: Phase,
    out: Outgoing,
    scratch: Vec<u8>,
    decompressed: Vec<u8>,
    compression: Option<Compression>,
    commands: Option<Outbox>,
    joined: bool,
    link: Arc<Link>,
    closed_by: Option<Component>,
    requested_name: Option<String>,
    exchange: Option<crate::session_keys::Exchange>,
    pending: Option<PendingEncryption>,
    cipher: Option<Cipher>,
    owner: bool,
}

struct OpenConnection<'a>(&'a AtomicUsize);

impl Drop for OpenConnection<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn run(
    stream: TcpStream,
    address: SocketAddr,
    id: ConnectionId,
    state: Arc<NetworkState>,
) {
    let _open = OpenConnection(&state.open);
    let outbox = Outbox::new();
    let mut connection = Connection {
        id,
        address,
        state: &state,
        phase: Phase::Handshake,
        out: Outgoing::default(),
        scratch: Vec::new(),
        decompressed: Vec::new(),
        compression: None,
        commands: Some(outbox.clone()),
        joined: false,
        link: Arc::new(Link::default()),
        closed_by: None,
        requested_name: None,
        exchange: None,
        pending: None,
        cipher: None,
        owner: false,
    };
    let reason = connection.serve(stream, &outbox).await;
    outbox.close();
    if connection.joined {
        connection.link.close(reason.clone());
        let _ = state.events.send(Event::Closed { id, reason });
    }
}

impl Connection<'_> {
    async fn serve(
        &mut self,
        mut stream: TcpStream,
        outbox: &Outbox,
    ) -> Component {
        let mut taken = Vec::new();
        let _ = stream.set_nodelay(true);
        let mut buffer = Vec::with_capacity(1024);
        let mut first_read = true;
        let read_timeout = crate::clock::real(self.state.read_timeout);
        let mut last_read = Instant::now();
        let timeout_sleep = sleep_until(last_read + read_timeout);
        tokio::pin!(timeout_sleep);
        let mut second = interval(crate::clock::real(RATE_PERIOD));
        second.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let unread = buffer.len();
            let flow = tokio::select! {
                read = stream.read_buf(&mut buffer) => {
                    match read {
                        Ok(0) => return closed_by_client(),
                        Err(_) => return internal_exception(crate::log::connection_reset()),
                        Ok(_) => {}
                    }
                    if let Some(cipher) = &mut self.cipher {
                        cipher.decrypt(&mut buffer[unread..]);
                    }
                    last_read = Instant::now();
                    if first_read {
                        first_read = false;
                        if let Some(answer) = self.legacy_reply(&buffer) {
                            if let Some(reply) = answer {
                                let _ = stream.write_all(&reply).await;
                            }
                            return closed_by_client();
                        }
                    }
                    self.receive_frames(&mut buffer)
                }
                () = outbox.ready() => {
                    outbox.swap(&mut taken);
                    let mut flow = Flow::Continue;
                    for command in taken.drain(..) {
                        if flow == Flow::Continue {
                            flow = self.command(command).await;
                        }
                    }
                    flow
                }
                () = &mut timeout_sleep, if !self.owner => {
                    let next_deadline = last_read + read_timeout;
                    if Instant::now() >= next_deadline {
                        return Component::translatable("disconnect.timeout", Vec::new());
                    }
                    timeout_sleep.as_mut().reset(next_deadline);
                    Flow::Continue
                }
                _ = second.tick(), if !self.joined => {
                    if self.link.over_rate_limit(self.state.rate_limit) {
                        self.disconnect(&Component::translatable(EXCEEDED_RATE, Vec::new()))
                    } else {
                        Flow::Continue
                    }
                }
            };
            if !self.out.is_empty() {
                if self.out.write_to(&mut stream).await.is_err() {
                    return internal_exception(crate::log::connection_reset());
                }
                self.scratch.shrink_to(KEPT_CAPACITY);
            }
            if flow == Flow::Close {
                return self.closed_by.take().unwrap_or_else(closed_by_client);
            }
        }
    }

    fn legacy_reply(&self, buffer: &[u8]) -> Option<Option<Vec<u8>>> {
        if !self.state.live.replies_to_status() || !self.state.legacy_status {
            return None;
        }
        let ping = legacy::detect(buffer)?;
        let host = match &ping {
            LegacyPing::Since1_4(Some(host)) => Some(host.as_str()),
            _ => None,
        };
        if !self.state.accepts_connection(host).ok()? {
            return Some(None);
        }
        let replies = self.state.replies.current();
        Some(Some(match ping {
            LegacyPing::Before1_3 => replies.legacy_before_1_3.clone(),
            LegacyPing::Since1_4(_) => replies.legacy_since_1_4.clone(),
        }))
    }

    fn receive_frames(&mut self, buffer: &mut Vec<u8>) -> Flow {
        let mut consumed = 0;
        let mut flow = Flow::Continue;
        while flow == Flow::Continue {
            match split_frame(&buffer[consumed..]) {
                Err(error) => flow = self.fail(error.java_message()),
                Ok(None) => break,
                Ok(Some((header, length))) => {
                    let start = consumed + header;
                    consumed = start + length;
                    flow = self.receive(&buffer[start..consumed]);
                }
            }
        }
        buffer.drain(..consumed);
        buffer.shrink_to(KEPT_CAPACITY);
        flow
    }

    fn receive(&mut self, body: &[u8]) -> Flow {
        let mut decompressed = std::mem::take(&mut self.decompressed);
        decompressed.clear();
        let packet = match &mut self.compression {
            None => body,
            Some(compression) => {
                let decoded =
                    compression
                        .decompressor
                        .decode(body, compression.threshold, &mut decompressed);
                if let Err(error) = decoded {
                    self.decompressed = decompressed;
                    self.decompressed.shrink_to(KEPT_CAPACITY);
                    return self.fail(&error.java_message());
                }
                &decompressed
            }
        };
        if packet.is_empty() {
            self.decompressed = decompressed;
            self.decompressed.shrink_to(KEPT_CAPACITY);
            return Flow::Continue;
        }
        let flow = match self.phase {
            Phase::Handshake => self.receive_handshake(packet),
            Phase::Status { requested } => self.receive_status(packet, requested),
            Phase::Login(state) => self.receive_login(packet, state),
            Phase::Configuration => self.receive_configuration(packet),
            Phase::Play => self.receive_play(packet),
        };
        self.decompressed = decompressed;
        self.decompressed.shrink_to(KEPT_CAPACITY);
        if flow == Flow::Continue {
            self.link.count_received();
        }
        flow
    }

    async fn command(&mut self, command: Command) -> Flow {
        match command {
            Command::Send(packet) => {
                if let Err(error) = self.try_send(&packet) {
                    return self.fail(&error);
                }
            }
            Command::SendOr(packet, fallback) => {
                if let Err(error) = self.try_send(&packet) {
                    log::warn_from(&log::network_thread(self.id), &crate::messages::undelivered(fallback.name, &error));
                    if let Err(error) = self.try_send(&fallback.packet) {
                        return self.fail(&error);
                    }
                }
            }
            Command::Skip(name, fallback) => {
                let exception = format!("io.netty.handler.codec.EncoderException: Failed to encode packet '{name}'");
                let thread = log::network_thread(self.id);
                log::error_from(&thread, &format!("Error sending packet {name}
{exception}"));
                if let Some(packet) = fallback {
                    log::warn_from(&thread, &crate::messages::undelivered(name, &format!("net.minecraft.network.SkipPacketEncoderException: {exception}")));
                    if let Err(error) = self.try_send(&packet) {
                        return self.fail(&error);
                    }
                }
            }
            Command::SendShared(packet) => {
                if let Err(error) = self.send_shared(packet) {
                    return self.fail(&error);
                }
            }
            Command::ApplyEncryption(profile) => return self.apply_encryption(profile),
            Command::FinishLogin(packet) => {
                self.send(&packet);
                self.phase = Phase::Login(LoginState::Switching);
            }
            Command::Disconnect(reason) => return self.disconnect(&reason),
            Command::Reserved(packets) => {
                for packet in packets.await.unwrap_or_default() {
                    if let Err(error) = self.try_send(&packet) {
                        return self.fail(&error);
                    }
                }
            }
        }
        Flow::Continue
    }

    fn enable_compression(&mut self) {
        if let Some(threshold) = self.state.compression_threshold {
            self.compression = Some(Compression {
                threshold,
                compressor: Compressor::default(),
                decompressor: Decompressor::default(),
            });
        }
    }

    fn send(&mut self, packet: &[u8]) {
        self.try_send(packet).expect("the server's own packets fit a frame");
    }

    fn try_send(&mut self, packet: &[u8]) -> Result<(), String> {
        let Some(compression) = &mut self.compression else {
            return self.push(packet);
        };
        if packet.len() < compression.threshold && packet.len() <= MAX_UNCOMPRESSED {
            return self.push_uncompressed(packet);
        }
        let mut body = std::mem::take(&mut self.scratch);
        body.clear();
        let pushed = match compression.compressor.encode(packet, compression.threshold, &mut body) {
            Ok(()) => self.push(&body),
            Err(error) => Err(error.java_message()),
        };
        self.scratch = body;
        pushed
    }

    fn send_shared(&mut self, packet: Arc<SharedPacket>) -> Result<(), String> {
        let Some(compression) = &mut self.compression else {
            return self.push(packet.bytes());
        };
        let threshold = compression.threshold;
        let length = packet.bytes().len();
        if length < threshold || length > MAX_UNCOMPRESSED {
            return self.try_send(packet.bytes());
        }
        let scratch = &mut self.scratch;
        let encoded = packet.encoded(threshold, |bytes| {
            scratch.clear();
            compression
                .compressor
                .encode(bytes, threshold, scratch)
                .expect("the length was checked against the limit");
            scratch.as_slice().into()
        });
        match encoded {
            Some(body) if body.len() >= SENT_IN_PLACE && self.cipher.is_none() => {
                frame_header_into(&mut self.out.bytes, body.len()).map_err(|_| frame_too_large(body.len()))?;
                self.out.follow_with(packet);
                Ok(())
            }
            Some(body) => self.push(body),
            None => self.try_send(packet.bytes()),
        }
    }

    fn push(&mut self, body: &[u8]) -> Result<(), String> {
        let start = self.out.bytes.len();
        frame_into(&mut self.out.bytes, body).map_err(|_| frame_too_large(body.len()))?;
        if let Some(cipher) = &mut self.cipher {
            cipher.encrypt(&mut self.out.bytes[start..]);
        }
        Ok(())
    }

    fn push_uncompressed(&mut self, packet: &[u8]) -> Result<(), String> {
        let start = self.out.bytes.len();
        frame_uncompressed_into(&mut self.out.bytes, packet).map_err(|_| frame_too_large(packet.len() + 1))?;
        if let Some(cipher) = &mut self.cipher {
            cipher.encrypt(&mut self.out.bytes[start..]);
        }
        Ok(())
    }

    fn notify(&self, event: Event) -> Flow {
        match self.state.events.send(event) {
            Ok(()) => Flow::Continue,
            Err(_) => Flow::Close,
        }
    }

    fn disconnect(&mut self, reason: &Component) -> Flow {
        self.closed_by = Some(reason.clone());
        match self.phase {
            Phase::Login(
                LoginState::Hello
                | LoginState::Key
                | LoginState::Authenticating
                | LoginState::ApplyingEncryption
                | LoginState::Verifying,
            ) => self.send(
                &calcite_protocol::login::login_disconnect(reason)
                    .expect("disconnect reasons fit a packet"),
            ),
            Phase::Configuration => self.send(&calcite_protocol::configuration::disconnect(reason)),
            Phase::Play => self.send(&calcite_protocol::play::disconnect(reason)),
            Phase::Handshake | Phase::Status { .. } | Phase::Login(LoginState::Switching) => {}
        }
        Flow::Close
    }

    fn fail(&mut self, message: &str) -> Flow {
        self.disconnect(&internal_exception(message))
    }
}
