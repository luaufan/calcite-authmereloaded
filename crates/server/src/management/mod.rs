mod auth;
mod connection;
pub mod decode;
mod discover;
pub mod dto;
mod frames;
mod handshake;
mod http;
mod http_aggregator;
mod http_decoder;
mod hub;
mod instant;
mod keystore;
mod rpc;
pub mod spec;
mod tls;

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::log;
use crate::properties::ManagementProperties;
use auth::Authentication;

pub use hub::{Hub, Notifier};
pub use rpc::Failure;

const SECRET_LENGTH: usize = 40;
const MAX_PORT: i32 = 65535;
const ACCEPT_POLL: Duration = Duration::from_millis(20);

pub struct ManagementRequest {
    pub client: u32,
    pub method: &'static spec::Method,
    pub param: Option<calcite_java::json::JsonElement>,
    pub reply: std::sync::mpsc::Sender<Result<calcite_java::json::JsonElement, Failure>>,
}

pub struct ManagementServer {
    hub: Arc<Hub>,
    acceptor: Option<JoinHandle<()>>,
}

pub fn create(properties: &ManagementProperties, heartbeat: i32, caller: &str) -> Result<Option<ManagementServer>, String> {
    if !properties.enabled {
        return Ok(None);
    }
    if !valid_secret(&properties.secret) {
        return Err("java.lang.IllegalStateException: Invalid management server secret, must be 40 alphanumeric characters".to_owned());
    }
    if !(0..=MAX_PORT).contains(&properties.port) {
        return Err(format!("java.lang.IllegalArgumentException: Port out of range: {}", properties.port));
    }
    let shown = host_and_port(&properties.host, properties.port);
    log::info_from(caller, &format!("Starting json RPC server on {shown}"));
    let tls = if properties.tls_enabled {
        Some(tls::server_config(&properties.tls_keystore, &properties.tls_keystore_password, caller)?)
    } else {
        None
    };
    let listener = bind(&properties.host, properties.port)?;
    let port = listener.local_addr().map_or(0, |address| address.port());
    let hub = Arc::new(Hub::new(Authentication::new(&properties.secret, &properties.allowed_origins), tls));
    let index = hub.next_loop();
    let accepting = Arc::clone(&hub);
    let acceptor = thread::Builder::new()
        .name(hub.loop_name(index))
        .spawn(move || accept(&listener, &accepting))
        .map_err(|error| format!("java.lang.IllegalStateException: {error}"))?;
    log::info_from(caller, &format!("Json-RPC Management connection listening on {}:{port}", properties.host));
    hub.schedule_heartbeat(heartbeat);
    Ok(Some(ManagementServer { hub, acceptor: Some(acceptor) }))
}

fn valid_secret(secret: &str) -> bool {
    secret.len() == SECRET_LENGTH && secret.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn host_and_port(host: &str, port: i32) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

fn bind(host: &str, port: i32) -> Result<TcpListener, String> {
    let addresses: Vec<SocketAddr> = (host, port as u16)
        .to_socket_addrs()
        .map_err(|error| format!("java.net.UnknownHostException: {host}: {error}"))?
        .collect();
    let address = addresses.iter().find(|address| matches!(address.ip(), IpAddr::V4(_))).or(addresses.first()).copied();
    let Some(address) = address else {
        return Err(format!("java.net.UnknownHostException: {host}"));
    };
    let listener = TcpListener::bind(address).map_err(|error| format!("java.net.BindException: {error}"))?;
    listener.set_nonblocking(true).map_err(|error| format!("java.net.BindException: {error}"))?;
    Ok(listener)
}

fn accept(listener: &TcpListener, hub: &Arc<Hub>) {
    while hub.running.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, address)) => connection::start(stream, crate::network::java_peer(address), hub),
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(ACCEPT_POLL),
            Err(_) => thread::sleep(ACCEPT_POLL),
        }
    }
}

impl ManagementServer {
    pub fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.hub)
    }

    pub fn stop(mut self) {
        self.hub.running.store(false, Ordering::Relaxed);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
        self.hub.stop();
    }
}

pub fn check() -> Result<(), String> {
    spec::check()
}
