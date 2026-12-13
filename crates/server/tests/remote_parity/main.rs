mod console;
mod diff;
#[path = "../common/keystore.rs"]
mod keystore;
mod launch;
mod tls;
mod management;
mod management_http;
mod query;
mod rcon;
#[allow(dead_code)]
#[path = "../network_parity/services.rs"]
mod services;
mod ws;

use std::path::Path;
use std::thread;

use launch::Server;
use services::{MOJANG_KEY, MockServices};
use calcite_parity::{scratch_dir, vanilla_server_with};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const BASE_PROPERTIES: &str = "online-mode=false\nserver-ip=127.0.0.1\nserver-port=0\nsync-chunk-writes=false\nlevel-type=flat\nlevel-seed=7\n";
const DONE: &str = "]: Done (";
const DISCOVERY_PROPERTY: &str = "-Dminecraft.api.discovery.host=";
const DISCOVERY_VARIABLE: &str = "MINECRAFT_API_DISCOVERY_HOST";

struct Side {
    transcript: Vec<String>,
}

fn side(name: &str, vanilla: bool, (extra, ready): (&str, &str), exchange: fn(u16) -> Vec<String>) -> (Side, std::path::PathBuf) {
    let dir = scratch_dir(&format!("remote-{name}-{}", if vanilla { "vanilla" } else { "ours" }));
    let port = launch::free_port();
    launch::prepare(&dir, &format!("{BASE_PROPERTIES}{extra}rcon.port={port}\nquery.port={port}\n"));
    let mut server = Server::start(if vanilla { launch::vanilla(&dir) } else { launch::ours(&dir) }, &dir);
    server.wait_for(DONE);
    server.wait_for(ready);
    let transcript = exchange(port);
    server.stop();
    (Side { transcript }, dir)
}

fn management_side(name: &str, vanilla: bool, _: (&str, &str), exchange: fn(u16) -> Vec<String>) -> (Side, std::path::PathBuf) {
    let dir = scratch_dir(&format!("remote-{name}-{}", if vanilla { "vanilla" } else { "ours" }));
    let port = launch::free_port();
    launch::prepare(&dir, &format!("{BASE_PROPERTIES}{}management-server-port={port}\n", management::PROPERTIES));
    std::fs::write(dir.join("usercache.json"), management::USER_CACHE).expect("the scratch dir is writable");
    let services = MockServices::start(&MOJANG_KEY);
    let command = if vanilla {
        vanilla_server_with(MANIFEST_DIR, &dir, &[format!("{DISCOVERY_PROPERTY}{}", services.discovery_url)], &["nogui"])
    } else {
        let mut ours = launch::ours(&dir);
        ours.env(DISCOVERY_VARIABLE, &services.discovery_url);
        ours
    };
    let mut server = Server::start(command, &dir);
    server.wait_for(DONE);
    let mut transcript = exchange(port);
    let watcher = management::shutdown_watch(port);
    server.stop();
    transcript.extend(management::shutdown_transcript(watcher));
    (Side { transcript }, dir)
}

fn tls_side(name: &str, vanilla: bool, _: (&str, &str), _: fn(u16) -> Vec<String>) -> (Side, std::path::PathBuf) {
    let dir = scratch_dir(&format!("remote-{name}-{}", if vanilla { "vanilla" } else { "ours" }));
    let port = launch::free_port();
    let tls = format!("management-server-enabled=true\nmanagement-server-secret={}\nmanagement-server-tls-keystore={}\nmanagement-server-tls-keystore-password={}\n", management::SECRET, keystore::KEYSTORE, keystore::PASSWORD);
    launch::prepare(&dir, &format!("{BASE_PROPERTIES}{tls}management-server-port={port}\n"));
    keystore::create_keystore(MANIFEST_DIR, &dir);
    let mut server = Server::start(if vanilla { launch::vanilla(&dir) } else { launch::ours(&dir) }, &dir);
    server.wait_for(DONE);
    let transcript = tls::transcript(port);
    server.stop();
    (Side { transcript }, dir)
}

type Runner = fn(&str, bool, (&str, &str), fn(u16) -> Vec<String>) -> (Side, std::path::PathBuf);

fn compare(name: &str, setup: (&str, &str), exchange: fn(u16) -> Vec<String>) {
    compare_with(name, setup, exchange, side);
}

fn compare_with(name: &str, setup: (&str, &str), exchange: fn(u16) -> Vec<String>, run: Runner) {
    let (vanilla, ours) = thread::scope(|scope| {
        let vanilla = scope.spawn(|| run(name, true, setup, exchange));
        let ours = scope.spawn(|| run(name, false, setup, exchange));
        (vanilla.join().expect("the vanilla side runs"), ours.join().expect("our side runs"))
    });
    let mut failures = Vec::new();
    if vanilla.0.transcript != ours.0.transcript {
        failures.push(format!("{name}: the exchanges differ\n{}", diff::differing_blocks(&vanilla.0.transcript, &ours.0.transcript)));
    }
    failures.extend(console::compare(Path::new(&vanilla.1), Path::new(&ours.1)));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn rcon_matches_vanilla() {
    compare("rcon", (rcon::PROPERTIES, rcon::READY), rcon::transcript);
}

#[test]
fn rcon_with_experiments_matches_vanilla() {
    compare("rcon-experiments", (rcon::EXPERIMENTS, rcon::READY), rcon::experiment_transcript);
}

#[test]
fn management_matches_vanilla() {
    compare_with("management", (management::PROPERTIES, management::READY), management::transcript, management_side);
}

#[test]
fn management_idle_handshake_matches_vanilla() {
    compare_with("management-idle", (management::PROPERTIES, management::READY), management::idle_transcript, management_side);
}

#[test]
fn management_http_matches_vanilla() {
    compare_with("management-http", (management::PROPERTIES, management::READY), management_http::transcript, management_side);
}

#[test]
fn management_tls_matches_vanilla() {
    compare_with("management-tls", (management::PROPERTIES, management::READY), tls::transcript, tls_side);
}

#[test]
fn query_matches_vanilla() {
    compare("query", (query::PROPERTIES, query::READY), query::transcript);
}
