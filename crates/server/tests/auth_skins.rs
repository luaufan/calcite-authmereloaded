use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::configuration::serverbound as configuration_in;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_nbt::Accounter;
use calcite_protocol::Reader;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::{Intention, Intent};
use calcite_protocol::play;
use calcite_protocol::{login, plain_text};

const CHAT_QUOTA: u64 = 2_097_152;
// The player id as the wire sends it.
const AUTH_TESTER_ID: u128 = 0x4332_32a0_4a35_3231_8a19_7183_55a8_7f90;

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const PORT: u16 = 25621;
const ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), PORT);
const VIEW_DISTANCE: i8 = 6;
const SKIN_PARTS: u8 = 127;
// The offline-mode UUID of AuthTester: md5("OfflinePlayer:AuthTester") with the name-uuid variant bits.
const AUTH_TESTER: &str = "433232a0-4a35-3231-8a19-718355a87f90";
// A textures property SkinsRestorer could have saved: base64 of {"textures":{"SKIN":{"url":"..."}}}
const SKIN_VALUE: &str = "dGV4dHVyZXMgewogICJTS0lOIjogewogICAgInVybCI6ICJodHRwOi8vZXhhbXBsZS9oZXJvLnBuZyIKICB9Cn0";
const SKIN_SIGNATURE: &str = "signature-of-hero";
const STARTUP: Duration = Duration::from_secs(240);
const RESPONSE: Duration = Duration::from_secs(10);

/// The whole run: the server starts with the AuthMe and SkinsRestorer replacements switched on, and
/// one bot player registers, changes its password, comes back, logs in with it, and swaps its skin.
#[test]
fn authme_and_skins_work_end_to_end() {
    let server = start_server();
    let mut logged_in = join("AuthTester");
    logged_in.expect_chat("Please register with /register <password> <password>");
    // the saved SkinsRestorer skin is already showing in the player list
    assert!(logged_in.has_skin(SKIN_VALUE), "the saved skin is applied at join");
    // commands wait for the login
    logged_in.command("list");
    logged_in.expect_chat("You have to log in before running commands!");
    logged_in.command("register hunter2 hunter2");
    logged_in.expect_chat("You are now registered and logged in!");
    logged_in.command("changepassword hunter2 newerpass newerpass");
    logged_in.expect_chat("Your password has been changed!");
    drop(logged_in);
    let mut back = join("AuthTester");
    back.expect_chat("Please log in with /login <password>");
    back.command("login wrongpass");
    back.expect_chat("Wrong password!");
    back.command("login newerpass");
    back.expect_chat("You are now logged in!");
    back.command("skin clear");
    back.expect_chat("Your skin has been cleared!");
    assert!(back.has_skin(""), "clearing removes the textures again");
    back.command("skin hero");
    back.expect_chat("Your skin has been set to hero!");
    assert!(back.has_skin(SKIN_VALUE), "the named skin is applied");
    drop(back);
    let dir = server.dir.clone();
    server.stop();
    // The account is stored in AuthMe's own database, with AuthMe's own hash format.
    let stored = fs::read(dir.join("authme.db")).expect("the authme database exists");
    assert!(
        stored.windows(b"authtester".len()).any(|window| window == b"authtester"),
        "the account is stored by lowercase name"
    );
    assert!(
        stored.windows(b"$SHA$".len()).any(|window| window == b"$SHA$"),
        "the password is stored in AuthMe's format"
    );
    assert!(fs::read_to_string(dir.join("SkinsRestorer/players").join(format!("{AUTH_TESTER}.player")))
        .expect("the skin choice is saved")
        .contains("hero"), "the saved choice names the skin");
}

struct Server {
    child: Child,
    dir: PathBuf,
}

impl Server {
    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_server() -> Server {
    let dir = calcite_parity::scratch_dir("auth-features");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch dir is writable");
    calcite_parity::provide_game_jar(MANIFEST_DIR, &dir);
    fs::write(dir.join("eula.txt"), "eula=true\n").expect("eula is written");
    fs::write(
        dir.join("server.properties"),
        concat!(
            "online-mode=false\n",
            "white-list=false\n",
            "auth-enabled=true\n",
            "skin-enabled=true\n",
            "server-port=25621\n",
            "level-type=minecraft\\:flat\n",
            "spawn-protection=0\n",
        ),
    )
    .expect("properties are written");
    // SkinsRestorer 14 data: the saved skin choice and its textures.
    fs::create_dir_all(dir.join("SkinsRestorer/Players")).expect("folders are writable");
    fs::create_dir_all(dir.join("SkinsRestorer/Skins")).expect("folders are writable");
    fs::write(dir.join("SkinsRestorer/Players/authtester.player"), "hero\n").expect("choice is written");
    fs::write(
        dir.join("SkinsRestorer/Skins/hero.skin"),
        format!("{SKIN_VALUE}\n{SKIN_SIGNATURE}\n"),
    )
    .expect("skin is written");
    let log = fs::File::create(dir.join("server.log")).expect("log file is writable");
    let mut child = Command::new(env!("CARGO_BIN_EXE_calcite-server"))
        .current_dir(&dir)
        .stdout(Stdio::from(log.try_clone().expect("log is clonable")))
        .stderr(Stdio::from(log))
        .spawn()
        .expect("the server starts");
    let started = Instant::now();
    loop {
        if TcpStream::connect(ADDRESS).is_ok() {
            break;
        }
        assert!(started.elapsed() < STARTUP, "the server accepts connections within {STARTUP:?}");
        match child.try_wait() {
            Ok(Some(status)) => panic!("the server exited early with {status}"),
            Ok(None) => {}
            Err(error) => panic!("the server could not be waited on: {error}"),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Server { child, dir }
}

struct Player {
    client: Client,
    skins: Vec<(String, String)>,
}

fn information() -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance: VIEW_DISTANCE,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: SKIN_PARTS,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

fn join(name: &str) -> Player {
    let mut client = Client::connect(ADDRESS).expect("server accepts connections");
    client
        .send(
            &Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "localhost".to_owned(),
                port: PORT,
                intent: Intent::Login,
            }
            .encode()
            .expect("short host"),
        )
        .expect("handshake sent");
    client
        .send(&login::hello(name, 0).expect("test names are short"))
        .expect("hello sent");
    let mut player = Player { client, skins: Vec::new() };
    #[derive(PartialEq)]
    enum State {
        Login,
        Configuration,
        Play,
    }
    let mut state = State::Login;
    while state != State::Play {
        let packet = match player.client.next(Duration::from_secs(30)).expect("socket works") {
            Event::Packet(packet) => packet,
            Event::Quiet => continue,
            other => panic!("the connection was not usable: {other:?}"),
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().expect("packet id");
        match state {
            State::Login => match id {
                login_out::SETUP_COMPRESSION => {
                    let threshold = reader.varint().expect("threshold");
                    player
                        .client
                        .setup_compression(usize::try_from(threshold).expect("threshold"));
                }
                login_out::LOGIN_FINISHED => {
                    player.client.finish_login(&packet).expect("acknowledgement sent");
                    player
                        .client
                        .send(&configuration::client_information(&information()).expect("short"))
                        .expect("information sent");
                    state = State::Configuration;
                }
                _ => {}
            },
            State::Configuration => match id {
                configuration_out::KEEP_ALIVE => {
                    let challenge = reader.i64().expect("challenge");
                    player
                        .client
                        .send(&configuration::keep_alive_reply(challenge))
                        .expect("keep-alive answered");
                }
                configuration_out::SELECT_KNOWN_PACKS => {
                    let mut reply = packet.clone();
                    reply[0] = configuration_in::SELECT_KNOWN_PACKS as u8;
                    player.client.send(&reply).expect("known packs sent");
                }
                configuration_out::FINISH_CONFIGURATION => {
                    player
                        .client
                        .send(&configuration::finish_configuration_reply())
                        .expect("configuration finished");
                    state = State::Play;
                }
                _ => {}
            },
            State::Play => unreachable!("the loop leaves once play is reached"),
        }
    }
    // Answer the play packets that come with the join itself.
    let entered = Instant::now();
    while entered.elapsed() < RESPONSE {
        let event = player.client.next(Duration::from_millis(500)).expect("socket works");
        match event {
            Event::Packet(packet) => {
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                match id {
                    play_out::KEEP_ALIVE => {
                        let challenge = reader.i64().expect("challenge");
                        player
                            .client
                            .send(&play::keep_alive_reply(challenge))
                            .expect("keep-alive answered");
                    }
                    play_out::PLAYER_POSITION => {
                        let teleport = reader.varint().expect("teleport id");
                        player
                            .client
                            .send(&play::accept_teleportation(teleport, &position(&mut reader)))
                            .expect("teleport confirmed");
                    }
                    play_out::PLAYER_INFO_UPDATE => player.read_info(&mut reader),
                    play_out::LOGIN => return player,
                    play_out::DISCONNECT => panic!("the server sent {packet:02x?}"),
                    _ => {}
                }
            }
            Event::Quiet => {}
            other => panic!("the connection was not usable: {other:?}"),
        }
    }
    panic!("the server never finished the join");
}

fn position(reader: &mut Reader) -> play::Position {
    play::Position {
        x: reader.f64().expect("x"),
        y: reader.f64().expect("y"),
        z: reader.f64().expect("z"),
        yaw: reader.f32().expect("yaw"),
        pitch: reader.f32().expect("pitch"),
        relatives: reader.i32().expect("relatives"),
    }
}

impl Player {
    fn read_info(&mut self, reader: &mut Reader) {
        let actions = reader.u8().expect("actions");
        let count = usize::try_from(reader.varint().expect("count")).expect("count");
        for _ in 0..count {
            let id = reader.uuid().expect("player id");
            let mut name = String::new();
            let mut textures = String::new();
            if actions & 1 != 0 {
                name = reader.utf(16).expect("player name");
                let properties = usize::try_from(reader.varint().expect("properties")).expect("properties");
                for _ in 0..properties {
                    let property = reader.utf(64).expect("property name");
                    let value = reader.utf(32767).expect("property value");
                    let signed = reader.bool().expect("signature flag");
                    if signed {
                        reader.utf(1024).expect("property signature");
                    }
                    if property == "textures" {
                        textures = value;
                    }
                }
                self.skip_session(reader);
            }
            if actions & 2 != 0 {
                self.skip_session(reader);
            }
            if actions & 4 != 0 {
                reader.varint().expect("game mode");
            }
            if actions & 8 != 0 {
                reader.bool().expect("listed flag");
            }
            if actions & 16 != 0 {
                reader.varint().expect("latency");
            }
            if actions & 32 != 0 && reader.bool().expect("display name flag") {
                reader.utf(32767).expect("display name");
            }
            if actions & 64 != 0 {
                reader.bool().expect("hat flag");
            }
            if actions & 1 != 0 && id == AUTH_TESTER_ID {
                self.skins.push((name, textures));
            }
        }
    }

    fn skip_session(&mut self, reader: &mut Reader) {
        if !reader.bool().expect("session flag") {
            return;
        }
        reader.uuid().expect("session id");
        reader.i64().expect("session expiry");
        let key = usize::try_from(reader.varint().expect("key length")).expect("key length");
        reader.bytes(key).expect("public key");
        let signature = usize::try_from(reader.varint().expect("signature length")).expect("signature length");
        reader.bytes(signature).expect("key signature");
    }

    fn command(&mut self, command: &str) {
        self.client
            .send(&play::chat_command(command))
            .expect("command sent");
    }

    /// Collects packets until a chat line that contains `part` shows up, or the connection goes quiet.
    fn expect_chat(&mut self, part: &str) {
        let waited = Instant::now();
        while waited.elapsed() < RESPONSE {
            let event = self.client.next(Duration::from_millis(500)).expect("socket works");
            match event {
                Event::Packet(packet) => {
                    let mut reader = Reader::new(&packet);
                    let id = reader.varint().expect("packet id");
                    match id {
                        play_out::KEEP_ALIVE => {
                            let challenge = reader.i64().expect("challenge");
                            self.client
                                .send(&play::keep_alive_reply(challenge))
                                .expect("keep-alive answered");
                        }
                        play_out::PLAYER_POSITION => {
                            let teleport = reader.varint().expect("teleport id");
                            self.client
                                .send(&play::accept_teleportation(teleport, &position(&mut reader)))
                                .expect("teleport confirmed");
                        }
                        play_out::PLAYER_INFO_UPDATE => self.read_info(&mut reader),
                        play_out::SYSTEM_CHAT => {
                            let mut accounter = Accounter::new(CHAT_QUOTA);
                            let (tag, size) =
                                calcite_nbt::read_any_prefix(reader.upcoming(), &mut accounter).expect("chat component");
                            reader.bytes(size).expect("component bytes");
                            if let Some(tag) = tag {
                                let line = plain_text(&tag);
                                if line.contains(part) {
                                    return;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Event::Quiet => {}
                other => panic!("the connection was not usable: {other:?}"),
            }
        }
        panic!("no chat line containing {part:?} arrived within {RESPONSE:?}");
    }

    /// Whether the last player list entry for the bot itself shows these textures.
    fn has_skin(&self, value: &str) -> bool {
        self.skins.last().is_some_and(|(_, textures)| textures == value)
    }
}

