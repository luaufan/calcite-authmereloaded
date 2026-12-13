use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use calcite_java::json::JsonElement;

use super::ManagementRequest;
use super::auth::{Check, unauthorized};
use super::frames::{self, Decoder, Frame};
use super::handshake::{Handshake, answer};
use super::http::Request;
use super::http_aggregator::{Aggregator, Outcome};
use super::http_decoder::{Chunk, Decoder as HttpDecoder, Part};
use super::hub::Hub;
use super::rpc::{Dispatch, Failure, Reply, handle_text};
use super::spec::Method;
use crate::clock::Moment;
use crate::log;
use crate::messages::Event;
use crate::remote::generic::current_thread;

const POLL: Duration = Duration::from_millis(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const READ_CHUNK: usize = 16384;
const TAIL_WARNING: &str = "An exceptionCaught() event was fired, and it reached at the tail of the pipeline. It usually means the last handler in the pipeline did not handle the exception.";

trait Socket: Read + Write + Send {
    fn shut(&mut self);
}

impl Socket for TcpStream {
    fn shut(&mut self) {
        let _ = self.shutdown(Shutdown::Both);
    }
}

impl Socket for rustls::StreamOwned<rustls::ServerConnection, TcpStream> {
    fn shut(&mut self) {
        self.conn.send_close_notify();
        let _ = self.flush();
        let _ = self.sock.shutdown(Shutdown::Both);
    }
}

pub fn start(stream: TcpStream, address: SocketAddr, hub: &Arc<Hub>) {
    let index = hub.next_loop();
    let id = hub.next_connection_id();
    let shared = Arc::clone(hub);
    let spawned = thread::Builder::new().name(hub.loop_name(index)).spawn(move || serve(stream, address, id, &shared));
    if let Ok(handle) = spawned {
        hub.keep_thread(handle);
    }
}

fn serve(stream: TcpStream, address: SocketAddr, id: u32, hub: &Arc<Hub>) {
    let shown = log::loggable_address(address, true);
    log_connection(id, &format!("Management connection opened for {shown}"));
    let opened = Moment::now();
    let outbox = hub.register(id);
    if stream.set_nonblocking(false).and_then(|()| stream.set_read_timeout(Some(POLL))).and_then(|()| stream.set_nodelay(true)).is_ok() {
        let mut session = Session {
            id,
            hub,
            outbox,
            pending: Vec::new(),
            upgraded: false,
            opened,
            http: HttpDecoder::default(),
            aggregator: Aggregator::default(),
            authenticated: false,
            token_in_protocol: false,
        };
        match hub.tls.clone() {
            Some(config) => {
                let waiting = || hub.running.load(Ordering::Relaxed) && opened.elapsed() < HANDSHAKE_TIMEOUT;
                if let Some(secured) = super::tls::accept(config, stream, &waiting) {
                    session.run(secured);
                }
            }
            None => session.run(stream),
        }
    }
    hub.unregister(id);
    log_connection(id, &format!("Management connection closed for {shown}"));
}

pub fn log_connection(id: u32, message: &str) {
    log::info_from(&current_thread(), &format!("RPC Connection #{id}: {message}"));
}

struct Session<'a> {
    id: u32,
    hub: &'a Arc<Hub>,
    outbox: Receiver<String>,
    pending: Vec<u8>,
    upgraded: bool,
    opened: Moment,
    http: HttpDecoder,
    aggregator: Aggregator,
    authenticated: bool,
    token_in_protocol: bool,
}

enum Step {
    Continue,
    Close,
}

impl Session<'_> {
    fn run(&mut self, mut socket: impl Socket) {
        let mut decoder = Decoder::default();
        while self.hub.running.load(Ordering::Relaxed) {
            if !self.upgraded && self.opened.elapsed() >= HANDSHAKE_TIMEOUT {
                break;
            }
            let step = if self.upgraded { self.read_frames(&mut socket, &mut decoder) } else { self.read_http(&mut socket) };
            match step {
                Ok(Step::Continue) => {}
                Ok(Step::Close) | Err(_) => break,
            }
            if self.drain(&mut socket).is_err() {
                break;
            }
        }
        socket.shut();
    }

    fn drain(&mut self, socket: &mut impl Socket) -> io::Result<()> {
        while let Ok(message) = self.outbox.try_recv() {
            if self.upgraded {
                socket.write_all(&frames::text(&message))?;
            }
        }
        socket.flush()
    }

    fn read_http(&mut self, socket: &mut impl Socket) -> io::Result<Step> {
        loop {
            let chunks = self.http.decode(&mut self.pending);
            if chunks.is_empty() {
                break;
            }
            for Chunk { part, bytes } in chunks {
                if let Some(step) = self.http_part(socket, part, bytes)? {
                    return Ok(step);
                }
            }
        }
        let mut chunk = [0u8; READ_CHUNK];
        match socket.read(&mut chunk) {
            Ok(0) => Ok(Step::Close),
            Ok(read) => {
                self.pending.extend_from_slice(&chunk[..read]);
                Ok(Step::Continue)
            }
            Err(error) if waiting(&error) => Ok(Step::Continue),
            Err(error) => Err(error),
        }
    }

    fn http_part(&mut self, socket: &mut impl Socket, part: Part, bytes: usize) -> io::Result<Option<Step>> {
        match &part {
            Part::Head(request) | Part::Invalid(request) => match self.hub.authentication.check(request) {
                Check::Allowed { token_in_protocol } => {
                    self.authenticated = true;
                    self.token_in_protocol |= token_in_protocol;
                }
                Check::Denied(reason) => {
                    socket.write_all(&unauthorized(reason))?;
                    socket.flush()?;
                    return Ok(Some(Step::Close));
                }
            },
            Part::Content | Part::Last { .. } if !self.authenticated => return Ok(Some(Step::Close)),
            Part::Content | Part::Last { .. } => {}
        }
        for outcome in self.aggregator.accept(part, bytes, &mut self.http) {
            match outcome {
                Outcome::Write(reply) => socket.write_all(&reply)?,
                Outcome::WriteAndClose(reply) => {
                    socket.write_all(&reply)?;
                    socket.flush()?;
                    return Ok(Some(Step::Close));
                }
                Outcome::Request(request) => {
                    if let Some(step) = self.handshake(socket, &request)? {
                        return Ok(Some(step));
                    }
                }
            }
        }
        Ok(None)
    }

    fn handshake(&mut self, socket: &mut impl Socket, request: &Request) -> io::Result<Option<Step>> {
        match answer(request, self.token_in_protocol) {
            Handshake::NotWebSocketPath => Ok(None),
            Handshake::UnsupportedVersion(reply) => {
                socket.write_all(&reply)?;
                Ok(None)
            }
            Handshake::Failed(reply) => {
                socket.write_all(&reply)?;
                socket.flush()?;
                Ok(Some(Step::Close))
            }
            Handshake::Upgraded(reply) => {
                socket.write_all(&reply)?;
                self.upgraded = true;
                Ok(Some(Step::Continue))
            }
        }
    }

    fn read_frames(&mut self, socket: &mut impl Socket, decoder: &mut Decoder) -> io::Result<Step> {
        loop {
            match decoder.next(&mut self.pending) {
                Ok(Some(frame)) => {
                    if let Step::Close = self.handle(socket, frame)? {
                        return Ok(Step::Close);
                    }
                }
                Ok(None) => break,
                Err(violation) => {
                    if let Some(close) = violation.close {
                        socket.write_all(&close)?;
                    }
                    tail_warning(&violation.exception);
                    socket.write_all(&frames::normal_closure())?;
                    socket.flush()?;
                    return Ok(Step::Close);
                }
            }
        }
        let mut chunk = [0u8; READ_CHUNK];
        match socket.read(&mut chunk) {
            Ok(0) => Ok(Step::Close),
            Ok(read) => {
                self.pending.extend_from_slice(&chunk[..read]);
                Ok(Step::Continue)
            }
            Err(error) if waiting(&error) => Ok(Step::Continue),
            Err(error) => Err(error),
        }
    }

    fn handle(&mut self, socket: &mut impl Socket, frame: Frame) -> io::Result<Step> {
        match frame {
            Frame::Text(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                match handle_text(&text, &Dispatcher { hub: self.hub, client: self.id }) {
                    Reply::Send(reply) => socket.write_all(&frames::text(&reply))?,
                    Reply::Fail(exception) => {
                        tail_warning(&exception);
                        socket.write_all(&frames::normal_closure())?;
                        socket.flush()?;
                        return Ok(Step::Close);
                    }
                    Reply::Nothing => {}
                }
            }
            Frame::Ping(payload) => socket.write_all(&frames::pong(&payload))?,
            Frame::Pong | Frame::Binary => {}
            Frame::Close(payload) => {
                socket.write_all(&frames::close(&payload))?;
                socket.flush()?;
                return Ok(Step::Close);
            }
        }
        Ok(Step::Continue)
    }
}

fn waiting(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn tail_warning(exception: &str) {
    log::warn_from(&current_thread(), &format!("{TAIL_WARNING}\n{exception}"));
}

struct Dispatcher<'a> {
    hub: &'a Hub,
    client: u32,
}

impl Dispatch for Dispatcher<'_> {
    fn started(&self) -> bool {
        self.hub.is_started()
    }

    fn run(&self, method: &'static Method, param: Option<JsonElement>) -> Result<JsonElement, Failure> {
        let Some(events) = self.hub.events() else {
            return Err(Failure::Internal(None));
        };
        let (reply, answered) = mpsc::channel();
        let request = ManagementRequest { client: self.client, method, param, reply };
        if events.send(Event::Management(request)).is_err() {
            return Err(Failure::Internal(None));
        }
        answered.recv().unwrap_or(Err(Failure::Internal(None)))
    }
}
