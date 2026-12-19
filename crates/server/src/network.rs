use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use calcite_protocol::connection_details::{KEY_ID, MalformedQuery, query_property};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;

use crate::connection;
use crate::log;
use crate::messages::EventSender;
use crate::registry_sync::RegistrySync;
use crate::session_keys::ServerKeys;
use crate::services::Services;
use crate::status::StatusBoard;

pub struct LiveFlags {
    pub replies_to_status: AtomicBool,
    pub accepts_transfers: AtomicBool,
}

impl LiveFlags {
    pub fn replies_to_status(&self) -> bool {
        self.replies_to_status.load(Ordering::Relaxed)
    }

    pub fn accepts_transfers(&self) -> bool {
        self.accepts_transfers.load(Ordering::Relaxed)
    }
}

pub struct NetworkState {
    pub replies: Arc<StatusBoard>,
    pub live: Arc<LiveFlags>,
    pub online_mode: bool,
    pub prevent_proxy_connections: bool,
    pub allowed_connection_ids: Option<Vec<String>>,
    pub legacy_status: bool,
    pub keys: ServerKeys,
    pub compression_threshold: Option<usize>,
    pub services: Arc<Services>,
    pub log_ips: bool,
    pub read_timeout: Duration,
    pub rate_limit: i32,
    pub sync: Arc<RegistrySync>,
    pub events: EventSender,
    pub open: Arc<AtomicUsize>,
    pub connections: AtomicU64,
    pub owner: Option<crate::messages::Profile>,
    pub notifier: crate::management::Notifier,
}

impl NetworkState {
    pub fn accepts_connection(&self, host: Option<&str>) -> Result<bool, MalformedQuery> {
        let Some(allowed) = &self.allowed_connection_ids else {
            return Ok(true);
        };
        let Some(host) = host else {
            return Ok(false);
        };
        Ok(query_property(host, KEY_ID)?.is_some_and(|id| allowed.contains(&id)))
    }
}

pub async fn accept(listener: TcpListener, state: Arc<NetworkState>) {
    loop {
        match listener.accept().await {
            Ok((stream, address)) => {
                state.open.fetch_add(1, Ordering::Relaxed);
                let id = state.connections.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(connection::run(
                    stream,
                    java_peer(address),
                    id,
                    Arc::clone(&state),
                ));
            }
            Err(error) => log::warn(&format!("Failed to accept a connection: {error}")),
        }
    }
}

pub fn java_peer(address: SocketAddr) -> SocketAddr {
    match address {
        SocketAddr::V6(v6) => match v6.ip().to_ipv4_mapped() {
            Some(ip) => SocketAddr::new(IpAddr::V4(ip), v6.port()),
            None => address,
        },
        SocketAddr::V4(_) => address,
    }
}

pub fn bind(server_ip: &str, port: i32, backlog: i32) -> io::Result<TcpListener> {
    let port = u16::try_from(port).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("port out of range:{port}"),
        )
    })?;
    if !server_ip.is_empty() {
        let address = (server_ip, port).to_socket_addrs()?.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{server_ip}: unknown host"),
            )
        })?;
        return listen(address, backlog);
    }
    listen(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)), backlog)
        .or_else(|_| listen(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)), backlog))
}

fn listen(address: SocketAddr, backlog: i32) -> io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    if address.is_ipv6() {
        socket.set_only_v6(false)?;
    }
    if cfg!(unix) {
        socket.set_reuse_address(true)?;
    }
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(backlog)?;
    TcpListener::from_std(socket.into())
}
