mod player;
mod process;
#[allow(dead_code)]
#[path = "../network_parity/services.rs"]
mod services;

use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::Duration;

use calcite_data::packets::play::clientbound as play_out;
use calcite_java::uuid::uuid_to_string;
use calcite_world::LevelData;
use serde_json::{Value, json};

use player::{Joined, Refused, join, mentions, varint_after_id};
use process::Embedded;
use services::{MOJANG_KEY, MockServices};

const CLIENT_JAR_VARIABLE: &str = "CALCITE_CLIENT_JAR";
const OWNER: &str = "Owner";
const OWNER_ID: u128 = 0x1234_5678_9abc_4def_8123_4567_89ab_cdef;
const SECOND_OWNER: &str = "Heir";
const SECOND_OWNER_ID: u128 = 0x0fed_cba9_8765_4321_8fed_cba9_8765_4321;
const GUEST: &str = "Guest";
const LAN_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
const LAN_PORT: u16 = 4445;
const STARTUP: Duration = Duration::from_secs(300);
const STEP: Duration = Duration::from_secs(10);
const PAUSED_SPAN: Duration = Duration::from_secs(3);
const CREATIVE: i32 = 1;
const CLOSE_TRIES: u32 = 20;
const CLOSE_POLL: Duration = Duration::from_millis(50);
const STARTING_VIEW: i32 = 10;
const STARTING_SIMULATION: i32 = 0;

fn launch(jar: &str, name: &str, id: u128, view_distance: i32) -> Value {
    json!({
        "owner": {"name": name, "id": uuid_to_string(id), "properties": []},
        "client_jar": jar,
        "options": {"view_distance": view_distance, "simulation_distance": 8, "entity_distance_scaling": 1.0, "sync_writes": true},
        "status_radius": 11,
    })
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("calcite-embedded-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("saves")).expect("the scratch folder is writable");
    dir
}

fn ready(server: &mut Embedded) -> SocketAddr {
    let ready = server.machine(0, "ready", STARTUP);
    let port = u16::try_from(ready["port"].as_i64().expect("a port")).expect("a TCP port");
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

fn joined(result: Result<Joined, Refused>) -> Joined {
    match result {
        Ok(joined) => joined,
        Err(Refused::Login(reason) | Refused::Closed(reason)) => panic!("the join was refused: {reason}"),
    }
}

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|listener| listener.local_addr()).expect("a free port").port()
}

fn lan_listener() -> UdpSocket {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, LAN_PORT)).expect("the LAN discovery port is free");
    socket.join_multicast_v4(&LAN_GROUP, &Ipv4Addr::UNSPECIFIED).expect("the LAN group can be joined");
    socket.set_read_timeout(Some(STEP)).expect("a read timeout");
    socket
}

fn listener_closes(address: SocketAddr) -> bool {
    (0..CLOSE_TRIES).any(|_| {
        let refused = TcpStream::connect(address).is_err();
        if !refused {
            std::thread::sleep(CLOSE_POLL);
        }
        refused
    })
}

fn first_session(dir: &Path, jar: &str, services: &MockServices) {
    let mut server = Embedded::start(dir, &launch(jar, OWNER, OWNER_ID, 12), &services.discovery_url);
    let address = ready(&mut server);
    assert!(server.logged("Starting integrated minecraft server version"));
    assert!(!server.logged("Done ("), "the dedicated ready line stays out of embedded mode");
    assert!(!server.machine_lines("chunks").is_empty(), "the loading screen gets chunk status maps");
    assert!(server.machine_lines("load").iter().any(|line| line["event"] == "finish"));

    let mark = server.mark();
    let mut owner = joined(join(address, "owner", None));
    assert!(!owner.encrypted, "the owner skips encryption");
    assert_eq!((owner.id, owner.name.as_str()), (OWNER_ID, OWNER), "the owner keeps the real profile");
    assert_eq!((owner.view_distance, owner.simulation_distance), (STARTING_VIEW, STARTING_SIMULATION));
    server.log(mark, "Changing view distance to 12, from 10", STEP);
    server.log(mark, "Changing simulation distance to 8, from 0", STEP);

    match join(address, "OWNER", None) {
        Err(Refused::Login(reason)) => assert!(reason.contains("multiplayer.disconnect.name_taken"), "{reason}"),
        _ => panic!("a second owner login is refused"),
    }

    let mark = server.mark();
    server.send(&json!({"type": "pause", "paused": true}));
    server.log(mark, "Saving and pausing game...", STEP);
    owner.collect(play_out::SET_TIME, Duration::from_millis(500));
    assert!(owner.collect(play_out::SET_TIME, PAUSED_SPAN).is_empty(), "a paused server stops ticking");
    server.send(&json!({"type": "pause", "paused": false}));
    assert!(owner.first(play_out::SET_TIME, STEP).is_some(), "unpausing synchronises the game time");

    let mark = server.mark();
    server.send(&json!({"type": "options", "options": {"view_distance": 6, "simulation_distance": 8, "entity_distance_scaling": 0.5, "sync_writes": false}}));
    server.log(mark, "Changing view distance to 6, from 12", STEP);
    let radius = owner.first(play_out::SET_CHUNK_CACHE_RADIUS, STEP).expect("the new view distance is sent");
    assert_eq!(varint_after_id(&radius), 6);

    let mark = server.mark();
    server.send(&json!({"type": "personal_game_mode", "game_mode": "creative"}));
    assert_eq!(server.machine(mark, "state", STEP)["personal_game_mode"], CREATIVE);

    let lan = lan_listener();
    let port = free_port();
    let mark = server.mark();
    server.send(&json!({"type": "publish", "port": port}));
    assert_eq!(server.machine(mark, "publish", STEP)["success"], true);
    server.log(mark, &format!("Published LAN server on port {port}"), STEP);
    let mut ping = [0u8; 256];
    let (length, _) = lan.recv_from(&mut ping).expect("a LAN ping arrives");
    let expected = format!("[MOTD]{OWNER} - world[/MOTD][AD]{port}[/AD]");
    assert_eq!(String::from_utf8_lossy(&ping[..length]), expected);

    let published = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut guest = joined(join(published, GUEST, Some(services)));
    assert!(guest.encrypted, "guests still sign in online");
    assert_eq!(guest.id, services::profile_id(GUEST));

    let mark = server.mark();
    server.send(&json!({"type": "unpublish"}));
    assert_eq!(server.machine(mark, "unpublish", STEP)["success"], true);
    server.log(mark, &format!("Unpublishing integrated server (was on port {port})"), STEP);
    let kicked = guest.first(play_out::DISCONNECT, STEP).expect("the guest is disconnected");
    assert!(mentions(&kicked, "multiplayer.disconnect.server_shutdown"));
    assert!(!owner.closed(Duration::from_secs(1)), "the owner stays");
    assert!(listener_closes(published), "the LAN listener is closed");

    let mark = server.mark();
    server.close_input();
    let status = server.wait_exit(STARTUP);
    assert!(status.success(), "{status:?}");
    server.log(mark, "Stopping server", STEP);
    let level = LevelData::load(&dir.join("saves/world")).expect("level.dat reads");
    assert_eq!(level.singleplayer_owner(), Some(OWNER_ID), "level.dat remembers the owner");
}

fn second_session(dir: &Path, jar: &str, services: &MockServices) {
    let mut server = Embedded::start(dir, &launch(jar, SECOND_OWNER, SECOND_OWNER_ID, 12), &services.discovery_url);
    let address = ready(&mut server);
    assert!(server.machine_lines("load").iter().any(|line| line["event"] == "focus"));
    let owner = joined(join(address, SECOND_OWNER, None));
    assert_eq!(owner.id, SECOND_OWNER_ID);
    assert_eq!(owner.game_mode, CREATIVE, "the new owner loads the data saved under singleplayer_uuid");
    let mark = server.mark();
    drop(owner);
    server.log(mark, "Stopping singleplayer server as player logged out", STEP);
    let status = server.wait_exit(STARTUP);
    assert!(status.success(), "{status:?}");
    let level = LevelData::load(&dir.join("saves/world")).expect("level.dat reads");
    assert_eq!(level.singleplayer_owner(), Some(SECOND_OWNER_ID));
}

#[test]
#[ignore = "needs CALCITE_CLIENT_JAR, the path of the Minecraft client jar"]
fn embedded_mode_hosts_singleplayer() {
    let jar = std::env::var(CLIENT_JAR_VARIABLE).expect("CALCITE_CLIENT_JAR names the client jar");
    let services = MockServices::start(&MOJANG_KEY);
    let dir = scratch_dir();
    first_session(&dir, &jar, &services);
    second_session(&dir, &jar, &services);
    let _ = fs::remove_dir_all(&dir);
}
