use std::net::SocketAddr;
use std::thread;

use calcite_bot::{Ending, Exchange, exchange};
use calcite_data::PROTOCOL_VERSION;
use calcite_protocol::handshake::{Intent, Intention};

use super::clock;
use super::tape::on_vanilla;
use super::waits::STEP;
use super::{send_frames, status_request};

pub const LISTED_GROUP: &str = "connection-ids";
pub const LISTED_PROPERTIES: &str = "allowed-connection-ids=alpha, ,beta\n";
pub const SEPARATORS_GROUP: &str = "connection-ids-separators";
pub const SEPARATORS_PROPERTIES: &str = "allowed-connection-ids=, ,\n";
const PING_CHANNEL: &str = "MC|PingHost";
const PING_PROTOCOL: u8 = 127;
const PORT: i32 = 25565;

fn utf16(text: &str, out: &mut Vec<u8>) {
    let units: Vec<u16> = text.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u16).to_be_bytes());
    for unit in units {
        out.extend_from_slice(&unit.to_be_bytes());
    }
}

fn ping_host(host: &str) -> Vec<u8> {
    let mut payload = vec![PING_PROTOCOL];
    utf16(host, &mut payload);
    payload.extend_from_slice(&PORT.to_be_bytes());
    let mut ping = vec![0xfe, 0x01, 0xfa];
    utf16(PING_CHANNEL, &mut ping);
    ping.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    ping.extend(payload);
    ping
}

fn status_to(host: &str) -> Vec<u8> {
    let intention = Intention { protocol_version: PROTOCOL_VERSION, host: host.to_owned(), port: PORT as u16, intent: Intent::Status };
    send_frames(&[intention.encode().expect("short host"), status_request()])
}

fn scenarios() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("status without an id", status_to("localhost")),
        ("status with a listed id", status_to("localhost?_id=alpha")),
        ("status with the second listed id", status_to("localhost?x=1&_id=beta")),
        ("status with an unlisted id", status_to("localhost?_id=gamma")),
        ("status with an empty id", status_to("localhost?_id=")),
        ("status with a broken query", status_to("localhost?_id=%zz")),
        ("legacy before 1.3", vec![0xfe]),
        ("legacy 1.4", vec![0xfe, 0x01]),
        ("legacy 1.6 without an id", ping_host("localhost")),
        ("legacy 1.6 with a listed id", ping_host("localhost?_id=beta")),
        ("legacy 1.6 with an unlisted id", ping_host("localhost?_id=gamma")),
        ("legacy 1.6 with a broken query", ping_host("localhost?_id=%zz")),
    ]
}

fn describe(exchange: &Exchange) -> String {
    let ending = match exchange.ending {
        Ending::Closed => "closed",
        Ending::Reset => "reset",
        Ending::StillOpen => "open",
    };
    format!("{ending} after {} bytes: {}", exchange.received.len(), String::from_utf8_lossy(&exchange.received).escape_debug())
}

pub fn compare(vanilla_address: SocketAddr, our_address: SocketAddr) -> Vec<String> {
    let mut failures = Vec::new();
    for (name, sent) in scenarios() {
        let vanilla_sent = sent.clone();
        let label = format!("connection ids {name}");
        let vanilla = thread::spawn(move || on_vanilla(vanilla_address, &label, || exchange(vanilla_address, &vanilla_sent, STEP).expect("vanilla answers")));
        let our = exchange(our_address, &sent, clock::scaled(our_address, STEP)).expect("our server answers");
        let vanilla = vanilla.join().expect("vanilla exchange thread");
        if vanilla != our {
            failures.push(format!("{name}:\n  vanilla {}\n  ours    {}", describe(&vanilla), describe(&our)));
        }
    }
    failures
}
