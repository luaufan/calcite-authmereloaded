use std::cell::{Cell, RefCell};
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;

use jiff::fmt::strtime;

pub const MAIN_THREAD: &str = "main";
pub const SERVER_THREAD: &str = "Server thread";
const EPOLL_THREAD: &str = "Netty Epoll IO #";
const NIO_THREAD: &str = "Netty NIO IO #";
const EPOLL_RESET: &str = "io.netty.channel.unix.Errors$NativeIoException: recvAddress(..) failed with error(-104): Connection reset by peer";
const NIO_RESET: &str = "java.net.SocketException: Connection reset";
static NATIVE_TRANSPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn use_native_transport(native: bool) {
    NATIVE_TRANSPORT.store(native, std::sync::atomic::Ordering::Relaxed);
}

fn epoll() -> bool {
    cfg!(target_os = "linux") && NATIVE_TRANSPORT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn network_thread(connection: u64) -> String {
    let name = if epoll() { EPOLL_THREAD } else { NIO_THREAD };
    format!("{name}{}", (connection + 1) % crate::config::event_loops() as u64)
}

pub fn connection_reset() -> &'static str {
    if epoll() { EPOLL_RESET } else { NIO_RESET }
}
const HIDDEN_ADDRESS: &str = "IP hidden";
pub const IO_THREAD: &str = "IO-Worker-1";

thread_local! {
    static DEFAULT_THREAD: Cell<&'static str> = const { Cell::new(SERVER_THREAD) };
}

pub fn as_thread<T>(thread: &'static str, run: impl FnOnce() -> T) -> T {
    let previous = DEFAULT_THREAD.replace(thread);
    let result = run();
    DEFAULT_THREAD.set(previous);
    result
}

pub fn info(message: &str) {
    line(DEFAULT_THREAD.get(), "INFO", message);
}

pub fn info_from(thread: &str, message: &str) {
    line(thread, "INFO", message);
}

pub fn warn(message: &str) {
    line(DEFAULT_THREAD.get(), "WARN", message);
}

pub fn warn_from(thread: &str, message: &str) {
    line(thread, "WARN", message);
}

pub fn error(message: &str) {
    line(DEFAULT_THREAD.get(), "ERROR", message);
}

pub fn error_from(thread: &str, message: &str) {
    line(thread, "ERROR", message);
}

#[derive(Default)]
pub struct Journal(RefCell<Vec<(&'static str, String)>>);

impl Journal {
    pub fn info(&self, message: String) {
        self.0.borrow_mut().push(("INFO", message));
    }

    pub fn warn(&self, message: String) {
        self.0.borrow_mut().push(("WARN", message));
    }

    pub fn flush(self) {
        for (level, message) in self.0.into_inner() {
            line(SERVER_THREAD, level, &message);
        }
    }
}

static GUI_QUEUE: Mutex<Option<Vec<String>>> = Mutex::new(None);

pub fn queue_for_gui() {
    if let Ok(mut queue) = GUI_QUEUE.lock() {
        queue.get_or_insert_with(Vec::new);
    }
}

#[cfg(feature = "gui")]
pub fn take_gui_lines() -> Vec<String> {
    GUI_QUEUE.lock().ok().and_then(|mut queue| queue.as_mut().map(std::mem::take)).unwrap_or_default()
}

fn line(thread: &str, level: &str, message: &str) {
    let now = calcite_java::time_zone::now();
    let time = strtime::format("%H:%M:%S", &now).unwrap_or_default();
    let text = format!("[{time}] [{thread}/{level}]: {message}
");
    print!("{text}");
    crate::log_file::write(&now, &text);
    if let Ok(mut queue) = GUI_QUEUE.lock()
        && let Some(queue) = queue.as_mut()
    {
        queue.push(format!("[{time} {level}]: {message}
"));
    }
}

pub fn loggable_address(address: SocketAddr, log_ips: bool) -> String {
    if !log_ips {
        return HIDDEN_ADDRESS.to_owned();
    }
    let host = match address.ip() {
        ip @ IpAddr::V4(_) => host_address(ip),
        ip @ IpAddr::V6(_) => format!("[{}]", host_address(ip)),
    };
    format!("/{host}:{}", address.port())
}

pub fn host_address(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => {
            let segments: Vec<String> = ip.segments().iter().map(|part| format!("{part:x}")).collect();
            segments.join(":")
        }
    }
}
