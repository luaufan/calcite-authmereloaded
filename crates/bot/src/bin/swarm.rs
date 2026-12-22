use std::collections::HashMap;
use std::env;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::net::SocketAddr;
use std::process::exit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::configuration::serverbound as configuration_in;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::play::{self, MovePlayer, Position};
use calcite_protocol::{Reader, login};

const TICK: Duration = Duration::from_millis(50);
const WALK_PER_TICK: f64 = 0.2;
const STEER_TRIES: u32 = 24;
const SHORTEST_DETOUR: u32 = 20;
const LONGEST_DETOUR: u32 = 160;
const CLEAR_TICKS: u32 = 40;
const CLIMB: f64 = 1.25;
const SAFE_DROP: f64 = 3.0;
const HALF_WIDTH: f64 = 0.301;
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const MIN_Y: f64 = -64.0;
const MOTION_BLOCKING: i32 = 4;
const PERFORM_RESPAWN: i32 = 0;
const VIEW_DISTANCE: i8 = 10;
const CHUNKS_PER_TICK: f32 = 25.0;
const SETTLE: Duration = Duration::from_secs(30);

static PLAYING: AtomicUsize = AtomicUsize::new(0);
static LOST: AtomicUsize = AtomicUsize::new(0);
static DEATHS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Login,
    Configuration,
    Play,
}

#[derive(Default)]
struct Ground {
    chunks: HashMap<(i32, i32), Box<[u16; 256]>>,
}

impl Ground {
    fn load(&mut self, reader: &mut Reader) -> Option<()> {
        let (x, z) = (reader.i32().ok()?, reader.i32().ok()?);
        for _ in 0..reader.varint().ok()? {
            let kind = reader.varint().ok()?;
            let count = usize::try_from(reader.varint().ok()?).ok()?;
            let mut longs = Vec::with_capacity(count);
            for _ in 0..count {
                longs.push(reader.i64().ok()? as u64);
            }
            if kind == MOTION_BLOCKING && count > 0 {
                let per_long = 256usize.div_ceil(count);
                let bits = 64 / per_long;
                let mut heights = Box::new([0; 256]);
                for (column, height) in heights.iter_mut().enumerate() {
                    *height = longs.get(column / per_long).map_or(0, |long| (long >> ((column % per_long) * bits) & ((1 << bits) - 1)) as u16);
                }
                self.chunks.insert((x, z), heights);
            }
        }
        Some(())
    }

    fn forget(&mut self, reader: &mut Reader) -> Option<()> {
        let packed = reader.i64().ok()?;
        self.chunks.remove(&(packed as i32, (packed >> 32) as i32));
        Some(())
    }

    fn top(&self, x: f64, z: f64) -> Option<f64> {
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        let heights = self.chunks.get(&(x >> 4, z >> 4))?;
        Some(MIN_Y + f64::from(heights[((z & 15) * 16 + (x & 15)) as usize]))
    }

    fn floor(&self, x: f64, z: f64) -> Option<f64> {
        let mut floor = f64::NEG_INFINITY;
        for (dx, dz) in [(-HALF_WIDTH, -HALF_WIDTH), (-HALF_WIDTH, HALF_WIDTH), (HALF_WIDTH, -HALF_WIDTH), (HALF_WIDTH, HALF_WIDTH)] {
            floor = floor.max(self.top(x + dx, z + dz)?);
        }
        Some(floor)
    }
}

struct Walker {
    position: Option<Position>,
    falling: f64,
    footing: f64,
    on_ground: bool,
    dead: bool,
    respawning: bool,
    goal: f64,
    heading: f64,
    hand: f64,
    detour: u32,
    next_detour: u32,
    clear: u32,
    seed: u64,
}

impl Walker {
    fn toward(goal: f64, seed: u64) -> Walker {
        Walker {
            position: None,
            falling: 0.0,
            footing: 0.0,
            on_ground: true,
            dead: false,
            respawning: false,
            goal,
            heading: goal,
            hand: 1.0,
            detour: 0,
            next_detour: SHORTEST_DETOUR,
            clear: 0,
            seed,
        }
    }

    fn random(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }

    fn ahead(&self, position: &Position, heading: f64) -> (f64, f64) {
        (position.x - heading.sin() * WALK_PER_TICK, position.z + heading.cos() * WALK_PER_TICK)
    }

    fn passable(&self, ground: &Ground, position: &Position, heading: f64) -> Option<bool> {
        let (x, z) = self.ahead(position, heading);
        ground.floor(x, z).map(|floor| floor <= position.y + CLIMB && floor >= self.footing - SAFE_DROP)
    }

    fn start_detour(&mut self) {
        if self.clear >= CLEAR_TICKS {
            self.hand = if self.random() < 0.5 { 1.0 } else { -1.0 };
        }
        self.clear = 0;
        self.detour = self.next_detour;
        self.next_detour = (self.next_detour * 2).min(LONGEST_DETOUR);
    }

    fn steer(&mut self, ground: &Ground, position: &Position) -> bool {
        let following = self.detour > 0;
        self.detour = self.detour.saturating_sub(1);
        if !following {
            match self.passable(ground, position, self.goal) {
                Some(true) => {
                    self.heading = self.goal;
                    self.clear += 1;
                    if self.clear == CLEAR_TICKS {
                        self.next_detour = SHORTEST_DETOUR;
                    }
                    return true;
                }
                Some(false) => {
                    self.heading = self.goal;
                    self.start_detour();
                }
                None => return false,
            }
        }
        let first = if following { self.heading - self.hand * FRAC_PI_2 } else { self.heading };
        for turn in 0..STEER_TRIES {
            let heading = first + self.hand * f64::from(turn) * TAU / f64::from(STEER_TRIES);
            if self.passable(ground, position, heading) == Some(true) {
                self.heading = heading;
                return true;
            }
        }
        false
    }

    fn step(&mut self, ground: &Ground) -> Option<Vec<u8>> {
        if self.dead {
            return None;
        }
        let mut position = self.position.take()?;
        if self.steer(ground, &position) {
            (position.x, position.z) = self.ahead(&position, self.heading);
        }
        if let Some(floor) = ground.floor(position.x, position.z) {
            if floor >= position.y {
                position.y = floor;
                self.falling = 0.0;
            } else {
                self.falling = (self.falling - GRAVITY) * DRAG;
                position.y = (position.y + self.falling).max(floor);
            }
            self.on_ground = position.y <= floor;
            if self.on_ground {
                self.falling = 0.0;
                self.footing = position.y;
            }
        }
        position.yaw = self.heading.to_degrees() as f32;
        let movement = MovePlayer {
            position: Some([position.x, position.y, position.z]),
            rotation: Some([position.yaw, 0.0]),
            on_ground: self.on_ground,
            horizontal_collision: false,
        };
        self.position = Some(position);
        Some(play::move_player(&movement))
    }
}

fn information() -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance: VIEW_DISTANCE,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: 0x7f,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

fn teleported(earlier: Option<&Position>, reader: &mut Reader) -> Option<(i32, Position)> {
    let id = reader.varint().ok()?;
    let mut values = [0.0; 6];
    for value in &mut values {
        *value = reader.f64().ok()?;
    }
    let (yaw, pitch, relatives) = (reader.f32().ok()?, reader.f32().ok()?, reader.i32().ok()?);
    let base = earlier.map_or(Position { x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, relatives: 0 }, |earlier| Position { x: earlier.x, y: earlier.y, z: earlier.z, yaw: earlier.yaw, pitch: earlier.pitch, relatives: 0 });
    let pick = |bit: i32, base: f64, value: f64| if relatives & (1 << bit) != 0 { base + value } else { value };
    Some((id, Position {
        x: pick(0, base.x, values[0]),
        y: pick(1, base.y, values[1]),
        z: pick(2, base.z, values[2]),
        yaw: pick(3, base.yaw.into(), yaw.into()) as f32,
        pitch: pick(4, base.pitch.into(), pitch.into()) as f32,
        relatives: 0,
    }))
}

struct Clock {
    first: Option<(i64, Instant)>,
    last: Option<(i64, Instant)>,
}

fn run(address: SocketAddr, name: &str, mut walker: Walker, measure_from: Instant, until: Instant) -> Result<Clock, String> {
    let mut client = Client::connect(address).map_err(|error| error.to_string())?;
    let intention = Intention { protocol_version: PROTOCOL_VERSION, host: "localhost".to_owned(), port: address.port(), intent: Intent::Login };
    let send = |client: &mut Client, packet: &[u8]| client.send(packet).map_err(|error| error.to_string());
    send(&mut client, &intention.encode().map_err(|error| format!("{error:?}"))?)?;
    send(&mut client, &login::hello(name, 0).map_err(|error| format!("{error:?}"))?)?;
    let mut state = State::Login;
    let mut ground = Ground::default();
    let mut next_tick = Instant::now() + TICK;
    let mut clock = Clock { first: None, last: None };
    while Instant::now() < until {
        let event = client.next(next_tick.saturating_duration_since(Instant::now())).map_err(|error| error.to_string())?;
        if Instant::now() >= next_tick {
            next_tick += TICK;
            if let Some(movement) = walker.step(&ground) {
                client.send_together(&[movement, play::client_tick_end()]).map_err(|error| error.to_string())?;
            }
        }
        let packet = match event {
            Event::Packet(packet) => packet,
            Event::Quiet => continue,
            other => return Err(format!("{other:?}")),
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().map_err(|error| format!("{error:?}"))?;
        match (state, id) {
            (State::Login, login_out::SETUP_COMPRESSION) => {
                let threshold = reader.varint().map_err(|error| format!("{error:?}"))?;
                client.setup_compression(usize::try_from(threshold).unwrap_or(0));
            }
            (State::Login, login_out::LOGIN_FINISHED) => {
                client.finish_login(&packet).map_err(|error| error.to_string())?;
                send(&mut client, &configuration::client_information(&information()).map_err(|error| format!("{error:?}"))?)?;
                state = State::Configuration;
            }
            (State::Login, login_out::LOGIN_DISCONNECT) | (State::Configuration, configuration_out::DISCONNECT) | (State::Play, play_out::DISCONNECT) => {
                return Err(format!("kicked {}", String::from_utf8_lossy(&packet[1..])));
            }
            (State::Configuration, configuration_out::KEEP_ALIVE) => {
                let challenge = reader.i64().map_err(|error| format!("{error:?}"))?;
                send(&mut client, &configuration::keep_alive_reply(challenge))?;
            }
            (State::Configuration, configuration_out::PING) => {
                let mut reply = vec![configuration_in::PONG as u8];
                reply.extend_from_slice(&reader.i32().map_err(|error| format!("{error:?}"))?.to_be_bytes());
                send(&mut client, &reply)?;
            }
            (State::Configuration, configuration_out::SELECT_KNOWN_PACKS) => {
                let mut reply = packet.clone();
                reply[0] = configuration_in::SELECT_KNOWN_PACKS as u8;
                send(&mut client, &reply)?;
            }
            (State::Configuration, configuration_out::FINISH_CONFIGURATION) => {
                send(&mut client, &configuration::finish_configuration_reply())?;
                state = State::Play;
            }
            (State::Play, play_out::KEEP_ALIVE) => {
                let challenge = reader.i64().map_err(|error| format!("{error:?}"))?;
                send(&mut client, &play::keep_alive_reply(challenge))?;
            }
            (State::Play, play_out::SET_TIME) if Instant::now() >= measure_from => {
                let reading = (reader.i64().map_err(|error| format!("{error:?}"))?, Instant::now());
                clock.first.get_or_insert(reading);
                clock.last = Some(reading);
            }
            (State::Play, play_out::CHUNK_BATCH_FINISHED) => {
                send(&mut client, &play::chunk_batch_received(CHUNKS_PER_TICK))?;
            }
            (State::Play, play_out::PLAYER_POSITION) => {
                let (teleport, position) = teleported(walker.position.as_ref(), &mut reader).ok_or("bad teleport")?;
                send(&mut client, &play::accept_teleportation(teleport, &position))?;
                if walker.position.is_none() {
                    send(&mut client, &play::player_loaded())?;
                    PLAYING.fetch_add(1, Ordering::Relaxed);
                } else if walker.respawning {
                    send(&mut client, &play::player_loaded())?;
                    walker.respawning = false;
                    walker.dead = false;
                } else {
                    walker.start_detour();
                    walker.heading += walker.hand * FRAC_PI_2;
                }
                walker.footing = position.y;
                walker.position = Some(position);
                walker.falling = 0.0;
            }
            (State::Play, play_out::LEVEL_CHUNK_WITH_LIGHT) => {
                ground.load(&mut reader).ok_or("bad chunk")?;
            }
            (State::Play, play_out::FORGET_LEVEL_CHUNK) => {
                ground.forget(&mut reader).ok_or("bad forget")?;
            }
            (State::Play, play_out::PLAYER_COMBAT_KILL) => {
                walker.dead = true;
                send(&mut client, &play::client_command(PERFORM_RESPAWN))?;
            }
            (State::Play, play_out::RESPAWN) => {
                walker.respawning = true;
                DEATHS.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
    Ok(clock)
}

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [address, count, seconds, gap] = &arguments[..] else {
        eprintln!("usage: swarm <address> <players> <seconds> <milliseconds between joins>");
        exit(2);
    };
    let parse = |text: &str, what: &str| -> u64 {
        text.parse().unwrap_or_else(|_| {
            eprintln!("{what} must be a whole number: {text}");
            exit(2);
        })
    };
    let address: SocketAddr = address.parse().unwrap_or_else(|_| {
        eprintln!("address must look like 127.0.0.1:25565: {address}");
        exit(2);
    });
    let (count, seconds, gap) = (parse(count, "players"), parse(seconds, "seconds"), parse(gap, "gap"));
    let joined = Instant::now() + Duration::from_millis(count * gap);
    let (measure_from, until) = (joined + SETTLE, joined + Duration::from_secs(seconds));
    let mut bots = Vec::new();
    for index in 0..count {
        bots.push(thread::spawn(move || {
            let name = format!("Bot{index}");
            let walker = Walker::toward(TAU * index as f64 / count as f64, index);
            match run(address, &name, walker, measure_from, until) {
                Ok(Clock { first: Some((start, from)), last: Some((end, to)) }) if to > from => Some((end - start) as f64 / (to - from).as_secs_f64()),
                Ok(_) => None,
                Err(reason) => {
                    LOST.fetch_add(1, Ordering::Relaxed);
                    eprintln!("{name} lost: {reason}");
                    None
                }
            }
        }));
        thread::sleep(Duration::from_millis(gap));
    }
    println!("all {count} started, {} playing", PLAYING.load(Ordering::Relaxed));
    let rates: Vec<f64> = bots.into_iter().filter_map(|bot| bot.join().ok().flatten()).collect();
    if rates.is_empty() {
        println!("no player saw the clock after {} s", SETTLE.as_secs());
    } else {
        let lowest = rates.iter().copied().fold(f64::INFINITY, f64::min);
        println!("players saw {:.2} ticks per second on average, {lowest:.2} at the lowest, over {} players", rates.iter().sum::<f64>() / rates.len() as f64, rates.len());
    }
    println!("{} of {count} played, {} lost, {} deaths", PLAYING.load(Ordering::Relaxed), LOST.load(Ordering::Relaxed), DEATHS.load(Ordering::Relaxed));
}
