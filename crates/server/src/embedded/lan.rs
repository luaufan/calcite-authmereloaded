use std::net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, Thread};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use super::launch::EmbeddedSettings;
use crate::log;
use crate::network::{self, NetworkState};

const PINGER_THREAD: &str = "LanServerPinger #";

pub struct Lan {
    runtime: Handle,
    network: OnceLock<Arc<NetworkState>>,
    group: SocketAddr,
    interval: Duration,
    backlog: i32,
    fallback_port: i32,
    pingers: AtomicU32,
    open: Mutex<Option<Open>>,
}

struct Open {
    listener: JoinHandle<()>,
    pinger: Pinger,
}

struct Pinger {
    running: Arc<AtomicBool>,
    thread: Thread,
}

impl Lan {
    pub fn new(settings: &EmbeddedSettings, backlog: i32) -> Result<Lan, String> {
        let group: Ipv4Addr = settings.lan_group.parse().map_err(|error| format!("lan-group {}: {error}", settings.lan_group))?;
        Ok(Lan {
            runtime: Handle::current(),
            network: OnceLock::new(),
            group: SocketAddr::from((group, settings.lan_port)),
            interval: Duration::from_millis(settings.lan_interval_millis),
            backlog,
            fallback_port: settings.fallback_port,
            pingers: AtomicU32::new(0),
            open: Mutex::new(None),
        })
    }

    pub fn attach(&self, network: Arc<NetworkState>) {
        let _ = self.network.set(network);
    }

    pub fn open(&self, port: i32, motd: &str) -> bool {
        let Some(network) = self.network.get() else {
            return false;
        };
        let listener = {
            let _entered = self.runtime.enter();
            match network::bind("", port, self.backlog) {
                Ok(listener) => listener,
                Err(_) => return false,
            }
        };
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
            return false;
        };
        let listener = self.runtime.spawn(network::accept(listener, Arc::clone(network)));
        let number = self.pingers.fetch_add(1, Ordering::Relaxed) + 1;
        let message = format!("[MOTD]{motd}[/MOTD][AD]{port}[/AD]").into_bytes();
        let running = Arc::new(AtomicBool::new(true));
        let pinging = Arc::clone(&running);
        let (group, interval) = (self.group, self.interval);
        let name = format!("{PINGER_THREAD}{number}");
        let spawned = thread::Builder::new().name(name.clone()).spawn(move || ping(&socket, &message, (group, interval), &pinging, &name));
        let thread = match spawned {
            Ok(handle) => handle.thread().clone(),
            Err(_) => {
                listener.abort();
                return false;
            }
        };
        if let Ok(mut open) = self.open.lock() {
            *open = Some(Open { listener, pinger: Pinger { running, thread } });
        }
        true
    }

    pub fn available_port(&self) -> i32 {
        TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|listener| listener.local_addr())
            .map_or(self.fallback_port, |address| i32::from(address.port()))
    }

    pub fn close_listener(&self) {
        if let Ok(mut open) = self.open.lock()
            && let Some(open) = open.as_mut()
        {
            open.listener.abort();
        }
    }

    pub fn stop_pinger(&self) {
        if let Ok(mut open) = self.open.lock()
            && let Some(Open { listener, pinger }) = open.take()
        {
            listener.abort();
            pinger.running.store(false, Ordering::Relaxed);
            pinger.thread.unpark();
        }
    }
}

fn ping(socket: &UdpSocket, message: &[u8], (group, interval): (SocketAddr, Duration), running: &AtomicBool, thread: &str) {
    while running.load(Ordering::Relaxed) {
        if let Err(error) = socket.send_to(message, group) {
            log::warn_from(thread, &format!("LanServerPinger failed to run\njava.io.IOException: {error}"));
            return;
        }
        thread::park_timeout(interval);
    }
}
