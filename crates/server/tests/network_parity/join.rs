mod comparison;
mod dispatch;

use std::collections::{BTreeMap, HashSet};
use std::env;
use std::net::SocketAddr;
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::Intent;
use calcite_protocol::play::{self, Position};
use calcite_protocol::{Reader, login};

use super::clock;
use super::light_updates;
use super::entity_moves::Places;
use super::intention;
use super::login::Target;
use super::online::{Key, answer};
use super::normalize::{Chunk, MessageSignature, hex};
use super::raw::{Flags, Recording, Taken};
use super::stepping::Stepping;
use super::tape::records;
use super::waits::{JOIN, LOGIN_LIMIT, RESPONSE, STEP};
use super::window::{Wait, Window, never_came, never_stepped, sent_after_close};

pub use comparison::{compare, compare_transcripts};
pub use dispatch::play_packet;

pub const SORTED_VALUES: &str = "sort values ";
pub const KEPT_INTERSECTIONS: &str = "keep intersections ";
const VIEW_DISTANCE: i8 = 7;
const SKIN_PARTS: u8 = 0x7f;
const TIMING_VARIABLE: &str = "PARITY_TIMING";

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Login,
    Configuration,
    Play,
}

#[derive(Default)]
pub struct Transcript {
    pub exact_pitches: bool,
    pub exact_items: bool,
    pub packets: Vec<String>,
    pub chunks: BTreeMap<(i32, i32), Chunk>,
    unconfirmed_teleport: Option<Vec<u8>>,
    defer_confirmation: bool,
    pub teleport: Option<(i32, Position)>,
    pub confirm_teleports: bool,
    pub confirm_on_chunk: Option<(i32, i32)>,
    pub mask_player_heads: bool,
    pub mask_mob_heads: bool,
    pub mask_hatched: bool,
    pub signatures: Vec<MessageSignature>,
    burst_blocks: Option<Vec<String>>,
    item_entities: HashSet<i32>,
    fresh_heads: HashSet<i32>,
    hatched_heads: HashSet<i32>,
    pub scattered_drops: bool,
    pub spawned: Vec<(i32, i32)>,
    pub mask_note_colors: bool,
    places: Places,
    pub state_id: i32,
    pub chunk_order: bool,
    batch: Vec<(i32, i32)>,
    chunk_steps: BTreeMap<(i32, i32), Option<usize>>,
    center: (i32, i32),
    pub hide_blocks: bool,
    pub hide_system_chat: bool,
    pub hide_player_chat: bool,
    pub container: i32,
    block_events: BTreeMap<Vec<u8>, Vec<u8>>,
    raw: Option<Recording>,
    pub masked_data: Option<u8>,
    pub dropped_data: Vec<u8>,
    pub hidden_movers: Vec<i32>,
    pub hidden_mover_kinds: Vec<i32>,
    pub drifting_kinds: Vec<i32>,
    pub scattered_kinds: Vec<i32>,
    pub mask_trails: bool,
    pub mask_team_members: bool,
    pub mask_map_rotations: bool,
    pub mask_plant_ages: bool,
    pub mask_spawn_times: bool,
    pub mask_equipment: bool,
    pub hide_mover_gear: bool,
    pub hide_combat_end: bool,
    pub refreshed_effect: Option<i32>,
    pub pulsing_kinds: Vec<i32>,
    pub attributes_last: bool,
    pub unsettled_end_light: bool,
    dimension: String,
    pub stepping: Stepping,
    pub time_syncs: u64,
}

pub trait Replies {
    fn reply(&mut self, packet: &[u8]);
}

impl Replies for Client {
    fn reply(&mut self, packet: &[u8]) {
        self.send(packet).expect("the server takes replies");
    }
}

pub type Awaited = fn(&str) -> bool;

pub struct Session {
    client: Client,
    pub transcript: Transcript,
    open: bool,
    label: String,
    speed: u32,
}

impl Transcript {
    pub fn drops(&self) -> super::drops::Drops {
        match (self.exact_items, self.scattered_drops) {
            (true, _) => super::drops::Drops::Exact,
            (false, true) => super::drops::Drops::Scattered,
            (false, false) => super::drops::Drops::Placed,
        }
    }

    pub fn flags(&self) -> Flags {
        Flags {
            defer_confirmation: self.defer_confirmation,
            mask_player_heads: self.mask_player_heads,
            mask_mob_heads: self.mask_mob_heads,
            mask_hatched: self.mask_hatched,
            scattered_drops: self.scattered_drops,
            mask_note_colors: self.mask_note_colors,
            chunk_order: self.chunk_order,
            hide_blocks: self.hide_blocks,
            hide_system_chat: self.hide_system_chat,
            hide_player_chat: self.hide_player_chat,
            masked_data: self.masked_data,
            dropped_data: self.dropped_data.clone(),
            hidden_movers: self.hidden_movers.clone(),
            hidden_mover_kinds: self.hidden_mover_kinds.clone(),
            drifting_kinds: self.drifting_kinds.clone(),
            scattered_kinds: self.scattered_kinds.clone(),
            mask_trails: self.mask_trails,
            mask_team_members: self.mask_team_members,
            mask_map_rotations: self.mask_map_rotations,
            mask_plant_ages: self.mask_plant_ages,
            mask_spawn_times: self.mask_spawn_times,
            mask_equipment: self.mask_equipment,
            hide_mover_gear: self.hide_mover_gear,
            hide_combat_end: self.hide_combat_end,
            refreshed_effect: self.refreshed_effect,
            pulsing_kinds: self.pulsing_kinds.clone(),
            attributes_last: self.attributes_last,
            exact_pitches: self.exact_pitches,
            exact_items: self.exact_items,
            unsettled_end_light: self.unsettled_end_light,
        }
    }

    pub fn set_flags(&mut self, flags: Flags) {
        self.defer_confirmation = flags.defer_confirmation;
        self.mask_player_heads = flags.mask_player_heads;
        self.mask_mob_heads = flags.mask_mob_heads;
        self.mask_hatched = flags.mask_hatched;
        self.scattered_drops = flags.scattered_drops;
        self.mask_note_colors = flags.mask_note_colors;
        self.chunk_order = flags.chunk_order;
        self.hide_blocks = flags.hide_blocks;
        self.hide_system_chat = flags.hide_system_chat;
        self.hide_player_chat = flags.hide_player_chat;
        self.masked_data = flags.masked_data;
        self.dropped_data = flags.dropped_data;
        self.hidden_movers = flags.hidden_movers;
        self.hidden_mover_kinds = flags.hidden_mover_kinds;
        self.drifting_kinds = flags.drifting_kinds;
        self.scattered_kinds = flags.scattered_kinds;
        self.mask_trails = flags.mask_trails;
        self.mask_team_members = flags.mask_team_members;
        self.mask_map_rotations = flags.mask_map_rotations;
        self.mask_plant_ages = flags.mask_plant_ages;
        self.mask_spawn_times = flags.mask_spawn_times;
        self.mask_equipment = flags.mask_equipment;
        self.hide_mover_gear = flags.hide_mover_gear;
        self.hide_combat_end = flags.hide_combat_end;
        self.refreshed_effect = flags.refreshed_effect;
        self.pulsing_kinds = flags.pulsing_kinds;
        self.attributes_last = flags.attributes_last;
        self.exact_pitches = flags.exact_pitches;
        self.exact_items = flags.exact_items;
        self.unsettled_end_light = flags.unsettled_end_light;
    }

    pub fn note(&mut self, note: String) {
        self.record(Taken::Note(note.clone()));
        self.push_note(note);
    }

    pub fn push_note(&mut self, note: String) {
        if let Some(prefixes) = note.strip_prefix(SORTED_VALUES) {
            self.sort_step_values(&prefixes.split(',').collect::<Vec<_>>());
            return;
        }
        if let Some(rule) = note.strip_prefix(KEPT_INTERSECTIONS) {
            let [id, subscription, once] = rule.split(',').collect::<Vec<_>>()[..] else {
                panic!("an intersection rule is an id, a subscription and whether each is kept once");
            };
            self.keep_step_intersections(id, subscription, once == "once");
            return;
        }
        if note.starts_with("step ") {
            self.hatched_heads.clear();
        }
        if self.attributes_last && note.starts_with("step ") {
            let start = self.current_step().map_or(0, |step| step + 1);
            let (mut attributes, rest): (Vec<String>, Vec<String>) = self.packets.drain(start..).partition(|entry| entry.starts_with("update_attributes "));
            attributes.sort();
            self.packets.extend(rest);
            self.packets.extend(attributes);
        }
        self.packets.push(note);
    }

    fn sort_step_values(&mut self, prefixes: &[&str]) {
        let start = self.current_step().map_or(0, |step| step + 1);
        let (mut values, rest): (Vec<String>, Vec<String>) = self.packets.drain(start..).partition(|entry| prefixes.iter().any(|prefix| entry.starts_with(prefix)));
        values.sort();
        self.packets.extend(rest);
        self.packets.extend(values);
    }

    fn keep_step_intersections(&mut self, id: &str, subscription: &str, once: bool) {
        let start = self.current_step().map_or(0, |step| step + 1);
        let mut kept: Vec<String> = Vec::new();
        for packet in self.packets.split_off(start) {
            let intersection = packet.starts_with(id) && packet.get(18..20) == Some(subscription);
            if !intersection || (once && !kept.contains(&packet)) {
                kept.push(packet);
            }
        }
        self.packets.extend(kept);
    }

    fn current_step(&self) -> Option<usize> {
        self.packets.iter().rposition(|entry| entry.starts_with("step "))
    }

    fn unsettled_light(&self, position: (i32, i32)) -> bool {
        self.unsettled_end_light && crate::portals::unsettled_end_light(&self.dimension, position.0, position.1)
    }

    fn drop_unsettled_light(&self, mut reader: Reader) -> bool {
        reader.varint().expect("packet id");
        self.unsettled_light((reader.varint().expect("chunk x"), reader.varint().expect("chunk z")))
    }

    fn fold_same_step_light(&mut self, mut reader: Reader) -> bool {
        reader.varint().expect("packet id");
        let position = (reader.varint().expect("chunk x"), reader.varint().expect("chunk z"));
        if self.chunk_steps.get(&position) != Some(&self.current_step()) {
            return false;
        }
        let Some(chunk) = self.chunks.get_mut(&position) else {
            return false;
        };
        chunk.light = light_updates::fold(&chunk.light, &light_updates::sections(reader));
        true
    }

    pub fn begin_burst(&mut self) {
        self.record(Taken::BurstStart);
        self.burst_blocks = Some(Vec::new());
    }

    pub fn end_burst(&mut self) {
        self.record(Taken::BurstEnd);
        let mut blocks = self.burst_blocks.take().unwrap_or_default();
        blocks.sort_unstable();
        self.packets.extend(blocks);
    }

    pub fn raw_events(&self) -> Vec<Taken> {
        self.raw.as_ref().expect("a taped transcript was recorded").events()
    }

    fn record(&mut self, event: Taken) {
        let flags = self.flags();
        if let Some(recording) = &mut self.raw {
            recording.push(flags, event);
        }
    }

    fn record_play(&mut self, packet: &[u8]) {
        let flags = self.flags();
        if let Some(recording) = &mut self.raw {
            recording.play(flags, packet);
        }
    }
}

impl Session {
    pub fn step(&mut self, label: &str, packets: &[Vec<u8>], quiet: Duration) {
        self.exchange(label, packets, quiet, quiet);
    }

    pub fn answered(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.exchange(label, packets, RESPONSE, STEP);
    }

    pub fn burst(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.transcript.begin_burst();
        self.exchange(label, packets, STEP, STEP);
        self.transcript.end_burst();
    }

    pub fn awaiting(&mut self, label: &str, packets: &[Vec<u8>], awaited: Awaited, quiet: Duration) {
        self.mark(label);
        if self.send_now(packets) {
            let quiet = self.scaled(quiet);
            self.receive_in(label, &Window::new(quiet, quiet, 1), Some(awaited));
        }
    }

    fn exchange(&mut self, label: &str, packets: &[Vec<u8>], first: Duration, quiet: Duration) {
        self.mark(label);
        if self.send_now(packets) {
            self.receive_in(label, &Window::new(self.scaled(first), self.scaled(quiet), 0), None);
        }
    }

    fn scaled(&self, wait: Duration) -> Duration {
        wait / self.speed
    }

    pub fn rest(&self, wait: Duration) {
        thread::sleep(self.scaled(wait));
    }

    pub fn until_chunks_settle(&mut self, label: &str, packets: &[Vec<u8>], quiet: Duration) -> Duration {
        self.mark(label);
        let quiet = self.scaled(quiet);
        let sent = Instant::now();
        let (mut count, mut grown) = (self.transcript.chunks.len(), sent);
        if !self.send_now(packets) {
            return Duration::ZERO;
        }
        while self.open && grown.elapsed() < quiet {
            if let Event::Packet(packet) = self.client.next(quiet.saturating_sub(grown.elapsed())).expect("socket works") {
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            }
            if self.transcript.chunks.len() > count {
                count = self.transcript.chunks.len();
                grown = Instant::now();
            }
        }
        grown - sent
    }

    pub fn mark(&mut self, label: &str) {
        super::progress::stepped(&self.label, label);
        self.transcript.note(format!("step {label}"));
    }

    pub fn defer_teleports(&mut self) {
        self.transcript.confirm_teleports = false;
        self.transcript.defer_confirmation = true;
    }

    pub fn confirm_teleport(&mut self) {
        self.transcript.defer_confirmation = false;
        if let Some(accept) = self.transcript.unconfirmed_teleport.take() {
            self.send_now(&[accept, play::player_loaded()]);
        }
    }

    pub fn send_now(&mut self, packets: &[Vec<u8>]) -> bool {
        if !self.open {
            let failure = sent_after_close();
            if !packets.is_empty() && !self.transcript.packets.contains(&failure) {
                self.transcript.note(failure);
            }
            return false;
        }
        if self.client.send_together(packets).is_err() {
            self.transcript.note("send failed".to_owned());
            self.open = false;
            return false;
        }
        true
    }

    pub fn into_transcript(self) -> Transcript {
        self.transcript
    }

    pub fn step_ticks(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.mark(label);
        self.transcript.stepping.arm();
        if self.send_now(packets) {
            let quiet = self.scaled(STEP);
            self.receive_until(label, &Window::new(quiet, quiet, 1), None, true);
        }
        self.transcript.stepping.disarm();
    }

    pub fn listen_for_sync(&mut self, wanted: u64, limit: Duration) -> bool {
        let started = Instant::now();
        while self.open && self.transcript.time_syncs < wanted {
            let left = limit.saturating_sub(started.elapsed());
            if left.is_zero() {
                return false;
            }
            self.receive_one(left);
        }
        self.open
    }

    pub fn step_for(&mut self, label: &str, packets: &[Vec<u8>], length: Duration) {
        self.mark(label);
        let length = self.scaled(length);
        let started = Instant::now();
        if !self.send_now(packets) {
            return;
        }
        while self.open {
            let left = length.saturating_sub(started.elapsed());
            if left.is_zero() {
                return;
            }
            self.receive_one(left);
        }
    }

    fn receive_one(&mut self, left: Duration) {
        match self.client.next(left).expect("socket works") {
            Event::Packet(packet) => {
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            }
            Event::Quiet => {}
            other => {
                self.transcript.note(format!("{other:?}"));
                self.open = false;
            }
        }
    }

    pub fn awaited(&mut self, label: &str, first: Duration) {
        self.mark(label);
        self.receive_in(label, &Window::new(self.scaled(first), self.scaled(STEP), 0), None);
    }

    pub fn listen(&mut self, label: &str, quiet: Duration) {
        let quiet = self.scaled(quiet);
        self.receive_in(label, &Window::new(quiet, quiet, 0), None);
    }

    pub fn receive_in(&mut self, label: &str, window: &Window, awaited: Option<Awaited>) {
        self.receive_until(label, window, awaited, false);
    }

    fn receive_until(&mut self, label: &str, window: &Window, mut awaited: Option<Awaited>, mut stepping: bool) {
        if !self.open {
            if awaited.is_some() || stepping {
                window.arrived();
            }
            return;
        }
        let (mut last, mut gap) = (Duration::ZERO, Duration::ZERO);
        let start = self.transcript.packets.len();
        loop {
            let wait = match window.wait(awaited.is_some() || stepping) {
                Wait::Listen(wait) => wait,
                Wait::Done => {
                    timing(&self.label, label, last, gap);
                    return;
                }
                Wait::Overran => {
                    self.transcript.note(if stepping { never_stepped(label) } else { window.overran(label) });
                    if awaited.is_some() || stepping {
                        window.arrived();
                    }
                    return;
                }
            };
            let packet = match self.client.next(wait).expect("socket works") {
                Event::Packet(packet) => packet,
                Event::Quiet => {
                    if awaited.take().is_some() {
                        self.transcript.note(never_came(label));
                        window.arrived();
                    }
                    if stepping {
                        stepping = false;
                        self.transcript.note(never_stepped(label));
                        window.arrived();
                    }
                    continue;
                }
                other => {
                    self.transcript.note(format!("{other:?}"));
                    self.open = false;
                    if awaited.is_some() || stepping {
                        window.arrived();
                    }
                    return;
                }
            };
            let mut reader = Reader::new(&packet);
            let id = reader.varint().expect("packet id");
            let heard = play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            if stepping && self.transcript.stepping.take_ended() {
                stepping = false;
                window.arrived();
            }
            if heard {
                window.heard(id == play_out::LEVEL_CHUNK_WITH_LIGHT);
                let at = window.started().elapsed();
                gap = gap.max(at - last);
                last = at;
                if awaited.is_some_and(|done| self.transcript.packets[start..].iter().any(|entry| done(entry))) {
                    awaited = None;
                    window.arrived();
                }
            }
        }
    }
}

fn timing(session: &str, label: &str, last: Duration, gap: Duration) {
    if env::var_os(TIMING_VARIABLE).is_some() {
        eprintln!("timing	{session}	{label:?}	{}	{}", last.as_millis(), gap.as_millis());
    }
}

pub fn information() -> ClientInformation {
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

fn converse(address: SocketAddr, name: &str) -> Transcript {
    join((address, None), name).transcript
}

pub fn join(target: Target, name: &str) -> Session {
    join_as(target, name, false)
}

pub fn join_deferred(target: Target, name: &str) -> Session {
    join_as(target, name, true)
}

pub fn join_scattered(target: Target, name: &str) -> Session {
    join_with(target, name, Transcript {
        scattered_drops: true,
        ..Transcript::default()
    })
}

fn join_as(target: Target, name: &str, defer_confirmation: bool) -> Session {
    join_with(target, name, Transcript {
        defer_confirmation,
        ..Transcript::default()
    })
}

fn join_with((address, services): Target, name: &str, mut transcript: Transcript) -> Session {
    if records(address) {
        transcript.raw = Some(Recording::default());
    }
    transcript.exact_pitches = super::pair::exact_pitches(address);
    transcript.exact_items = super::pair::exact_items(address);
    let speed = clock::speed(address);
    let started = Instant::now();
    let mut client = Client::connect(address).expect("server accepts connections");
    client
        .send(&intention(PROTOCOL_VERSION, Intent::Login))
        .expect("handshake sent");
    client
        .send(&login::hello(name, 0).expect("short name"))
        .expect("hello sent");
    let mut state = State::Login;
    let mut meaningful = Instant::now();
    let mut gap = Duration::ZERO;
    let mut logged_in = false;
    loop {
        let wait = if logged_in {
            (JOIN / speed).saturating_sub(meaningful.elapsed())
        } else {
            LOGIN_LIMIT
        };
        let packet = match client.next(wait).expect("socket works") {
            Event::Packet(packet) => packet,
            Event::Quiet if logged_in => {
                timing(&format!("{address} {name}"), "join", started.elapsed(), gap);
                return Session {
                    client,
                    transcript,
                    open: true,
                    label: format!("{address} {name}"),
                    speed,
                };
            }
            other => {
                transcript.note(format!("{other:?}"));
                return Session {
                    client,
                    transcript,
                    open: false,
                    label: format!("{address} {name}"),
                    speed,
                };
            }
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().expect("packet id");
        match state {
            State::Login => match id {
                login_out::KEY => {
                    answer(&mut client, &packet, Some(Key::valid(name)), services);
                }
                login_out::APPLY_OPTIONS => {
                    client.apply_encryption().expect("options applied sent");
                }
                login_out::SETUP_COMPRESSION => {
                    let threshold = reader.varint().expect("threshold");
                    client.setup_compression(usize::try_from(threshold).expect("threshold"));
                }
                login_out::LOGIN_FINISHED => {
                    client.finish_login(&packet).expect("acknowledgement sent");
                    client
                        .send(&configuration::client_information(&information()).expect("short"))
                        .expect("information sent");
                    state = State::Configuration;
                }
                _ => transcript.note(format!("login {}", hex(&packet))),
            },
            State::Configuration => match id {
                configuration_out::KEEP_ALIVE => {
                    let challenge = reader.i64().expect("challenge");
                    client
                        .send(&configuration::keep_alive_reply(challenge))
                        .expect("keep-alive answered");
                }
                configuration_out::SELECT_KNOWN_PACKS => {
                    let mut reply = packet.clone();
                    reply[0] =
                        calcite_data::packets::configuration::serverbound::SELECT_KNOWN_PACKS as u8;
                    client.send(&reply).expect("known packs sent");
                }
                configuration_out::FINISH_CONFIGURATION => {
                    client
                        .send(&configuration::finish_configuration_reply())
                        .expect("configuration finished");
                    state = State::Play;
                    meaningful = Instant::now();
                }
                configuration_out::DISCONNECT => {
                    transcript.note(format!("disconnect {}", hex(&packet)));
                }
                _ => {}
            },
            State::Play => {
                logged_in |= id == play_out::LOGIN;
                if play_packet(&mut client, id, &packet, reader, &mut transcript) {
                    gap = gap.max(meaningful.elapsed());
                    meaningful = Instant::now();
                }
            }
        }
    }
}
