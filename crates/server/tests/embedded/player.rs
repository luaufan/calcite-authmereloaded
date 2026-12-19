use std::net::SocketAddr;
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event, encryption};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::{Reader, login, play};

use super::services::MockServices;

const JOIN_LIMIT: Duration = Duration::from_secs(60);
const MAX_TEXT: usize = 32767;
const SKIN_PARTS: u8 = 0x7f;
const VIEW_DISTANCE: i8 = 12;

pub struct Joined {
    pub client: Client,
    pub id: u128,
    pub name: String,
    pub encrypted: bool,
    pub game_mode: i32,
    pub view_distance: i32,
    pub simulation_distance: i32,
}

pub enum Refused {
    Login(String),
    Closed(String),
}

pub fn join(address: SocketAddr, name: &str, services: Option<&MockServices>) -> Result<Joined, Refused> {
    let mut client = Client::connect(address).expect("the server accepts connections");
    let intention = Intention { protocol_version: PROTOCOL_VERSION, host: "localhost".to_owned(), port: address.port(), intent: Intent::Login };
    client.send(&intention.encode().expect("short host")).expect("handshake sent");
    client.send(&login::hello(name, 0).expect("short name")).expect("hello sent");
    let mut encrypted = false;
    let mut profile = None;
    let mut configuring = false;
    let deadline = Instant::now() + JOIN_LIMIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let packet = match client.next(left).expect("the socket works") {
            Event::Packet(packet) => packet,
            other => return Err(Refused::Closed(format!("{other:?}"))),
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().expect("packet id");
        if profile.is_none() {
            match id {
                login_out::KEY => {
                    encrypted = true;
                    let services = services.expect("only guests are asked to encrypt");
                    let request = login::read_key_request(&packet).expect("a key request");
                    let answer = encryption::answer(&request, name).expect("an X25519 key");
                    services.expect_join(name, &answer.join_id);
                    client.send(&answer.packet()).expect("key sent");
                    client.prepare_encryption(answer.cipher);
                }
                login_out::APPLY_OPTIONS => client.apply_encryption().expect("options applied sent"),
                login_out::SETUP_COMPRESSION => {
                    let threshold = reader.varint().expect("threshold");
                    client.setup_compression(usize::try_from(threshold).expect("a threshold"));
                }
                login_out::LOGIN_FINISHED => {
                    let uuid = reader.uuid().expect("profile id");
                    let profile_name = reader.utf(MAX_TEXT).expect("profile name");
                    client.finish_login(&packet).expect("acknowledgement sent");
                    client.send(&configuration::client_information(&information()).expect("short")).expect("information sent");
                    profile = Some((uuid, profile_name));
                }
                login_out::LOGIN_DISCONNECT => return Err(Refused::Login(reader.utf(MAX_TEXT).expect("a reason"))),
                _ => {}
            }
            continue;
        }
        if !configuring {
            match id {
                configuration_out::KEEP_ALIVE => {
                    let challenge = reader.i64().expect("challenge");
                    client.send(&configuration::keep_alive_reply(challenge)).expect("keep-alive answered");
                }
                configuration_out::SELECT_KNOWN_PACKS => {
                    let mut reply = packet.clone();
                    reply[0] = calcite_data::packets::configuration::serverbound::SELECT_KNOWN_PACKS as u8;
                    client.send(&reply).expect("known packs sent");
                }
                configuration_out::FINISH_CONFIGURATION => {
                    client.send(&configuration::finish_configuration_reply()).expect("configuration finished");
                    configuring = true;
                }
                _ => {}
            }
            continue;
        }
        if id == play_out::LOGIN {
            let (id, name) = profile.take().expect("logged in");
            let (view_distance, simulation_distance, game_mode) = read_login(&mut reader);
            return Ok(Joined { client, id, name, encrypted, game_mode, view_distance, simulation_distance });
        }
    }
}

impl Joined {
    pub fn collect(&mut self, wanted: i32, quiet: Duration) -> Vec<Vec<u8>> {
        let deadline = Instant::now() + quiet;
        let mut found = Vec::new();
        while let Some(packet) = self.next_until(deadline) {
            if packet_id(&packet) == wanted {
                found.push(packet);
            }
        }
        found
    }

    pub fn first(&mut self, wanted: i32, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        while let Some(packet) = self.next_until(deadline) {
            if packet_id(&packet) == wanted {
                return Some(packet);
            }
        }
        None
    }

    pub fn closed(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.client.next(left) {
                Ok(Event::Packet(packet)) => self.answer(&packet),
                Ok(Event::Quiet) => return false,
                Ok(_) | Err(_) => return true,
            }
        }
    }

    fn next_until(&mut self, deadline: Instant) -> Option<Vec<u8>> {
        let left = deadline.saturating_duration_since(Instant::now());
        match self.client.next(left).expect("the socket works") {
            Event::Packet(packet) => {
                self.answer(&packet);
                Some(packet)
            }
            _ => None,
        }
    }

    fn answer(&mut self, packet: &[u8]) {
        let mut reader = Reader::new(packet);
        if matches!(reader.varint(), Ok(id) if id == play_out::KEEP_ALIVE) {
            let challenge = reader.i64().expect("challenge");
            self.client.send(&play::keep_alive_reply(challenge)).expect("keep-alive answered");
        }
    }
}

pub fn packet_id(packet: &[u8]) -> i32 {
    Reader::new(packet).varint().expect("packet id")
}

pub fn varint_after_id(packet: &[u8]) -> i32 {
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    reader.varint().expect("a varint field")
}

pub fn mentions(packet: &[u8], text: &str) -> bool {
    String::from_utf8_lossy(packet).contains(text)
}

fn read_login(reader: &mut Reader) -> (i32, i32, i32) {
    reader.i32().expect("entity id");
    reader.bool().expect("hardcore");
    let levels = reader.varint().expect("level count");
    for _ in 0..levels {
        reader.utf(MAX_TEXT).expect("level name");
    }
    reader.varint().expect("max players");
    let view_distance = reader.varint().expect("view distance");
    let simulation_distance = reader.varint().expect("simulation distance");
    reader.bool().expect("reduced debug info");
    reader.bool().expect("death screen");
    reader.bool().expect("limited crafting");
    reader.varint().expect("dimension type");
    reader.utf(MAX_TEXT).expect("dimension");
    let game_mode = reader.varint().expect("game mode");
    (view_distance, simulation_distance, game_mode)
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
