use calcite_java::mth::pack_degrees;
use calcite_java::round_double;
use calcite_protocol::play::{self, Delta, Path, Spawned};

use crate::config::Tracking;
use crate::game::play::{DirtyData, Live};

const NO_UPDATE_INTERVAL: i32 = i32::MAX;
const TRUNCATION_STEPS: f64 = 4096.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    Trackers,
    TrackersAndSelf,
}

pub struct Pace<'a> {
    pub interval: i32,
    pub track_delta: bool,
    pub stepped: bool,
    pub tuning: &'a Tracking,
    pub minecart_steps: bool,
}

#[derive(Default)]
pub struct Riding {
    pub passengers: Vec<i32>,
    pub vehicle: Option<(i32, Vec<i32>)>,
    pub leash_holder: Option<i32>,
}

pub trait Subject {
    fn live(&self) -> Live;
    fn position(&self) -> [f64; 3];
    fn update_data_before_sync(&mut self);
    fn data_dirty(&self) -> bool;
    fn take_dirty_data(&mut self) -> Option<DirtyData>;
    fn take_dirty_attributes(&mut self) -> Option<Vec<u8>>;
    fn clear_needs_sync(&mut self);
    fn take_sync_velocity(&mut self) -> bool;
    fn take_sync_position(&mut self) -> bool;
    fn pairing_extras(&self) -> Vec<Vec<u8>>;
    fn collisions(&self) -> Option<[bool; 2]>;

    fn take_cart_steps(&mut self) -> Option<Vec<play::CartStep>> {
        None
    }

    fn requires_precise_position(&self) -> bool {
        false
    }

    fn add_entity_data(&self) -> i32 {
        0
    }

    fn spawn_position(&self) -> Option<[f64; 3]> {
        None
    }
}

pub struct Synced {
    base: [f64; 3],
    last_movement: [f64; 3],
    last_rotation: [i8; 2],
    last_head: i8,
    tick_count: i32,
    teleport_delay: i32,
    was_on_ground: bool,
    tracked_data: Option<Vec<u8>>,
    ticks_since_last_step: i32,
    steps: Vec<([f64; 3], i32)>,
    last_passengers: Vec<i32>,
    was_riding: bool,
}

struct Move {
    packet: Vec<u8>,
    position: bool,
    rotation: bool,
    head: bool,
}

impl Synced {
    pub fn new(live: &Live, tracked_data: Option<Vec<u8>>) -> Synced {
        Synced {
            base: live.position,
            last_movement: live.delta,
            last_rotation: live.rotation.map(pack_degrees),
            last_head: pack_degrees(live.head),
            tick_count: 0,
            teleport_delay: 0,
            was_on_ground: live.on_ground,
            tracked_data,
            ticks_since_last_step: -1,
            steps: Vec::new(),
            last_passengers: Vec::new(),
            was_riding: false,
        }
    }

    pub fn pairing(&self, live: &Live, subject: &dyn Subject, (entity_type, data): (i32, i32), riding: &Riding) -> Vec<Vec<u8>> {
        let [y_rot, x_rot] = self.last_rotation;
        let mut packets = vec![
            play::bundle_delimiter(),
            play::add_entity(&Spawned {
                id: live.id,
                uuid: live.uuid,
                entity_type,
                position: subject.spawn_position().unwrap_or(self.base),
                movement: self.last_movement,
                x_rot,
                y_rot,
                head: self.last_head,
                data,
            }),
        ];
        packets.extend(self.tracked_data.iter().cloned());
        packets.extend(subject.pairing_extras());
        if !riding.passengers.is_empty() {
            packets.push(play::set_passengers(live.id, &riding.passengers));
        }
        if let Some((vehicle, passengers)) = &riding.vehicle {
            packets.push(play::set_passengers(*vehicle, passengers));
        }
        if let Some(holder) = riding.leash_holder {
            packets.push(play::set_entity_link(live.id, holder));
        }
        packets.push(play::bundle_delimiter());
        packets
    }

    pub fn tick_count(&self) -> i32 {
        self.tick_count
    }

    pub fn pass_steadily(&mut self, interval: i32) -> bool {
        if !self.last_passengers.is_empty() || interval != NO_UPDATE_INTERVAL && self.tick_count % interval == 0 {
            return false;
        }
        self.ticks_since_last_step += 1;
        self.tick_count += 1;
        true
    }

    pub fn send_changes(&mut self, subject: &mut dyn Subject, pace: &Pace, riding: Riding) -> Vec<(Audience, Vec<u8>)> {
        subject.update_data_before_sync();
        let live = subject.live();
        let mut out = Vec::new();
        if riding.passengers != self.last_passengers {
            out.push((Audience::Trackers, play::set_passengers(live.id, &riding.passengers)));
            self.last_passengers = riding.passengers;
        }
        self.ticks_since_last_step += 1;
        if subject.take_sync_position() {
            if pace.stepped {
                self.add_step(live.position);
            } else {
                self.tick_count = next_interval(self.tick_count, pace.interval);
            }
        }
        let periodic = pace.interval != NO_UPDATE_INTERVAL && self.tick_count % pace.interval == 0;
        if live.needs_sync || periodic || subject.data_dirty() {
            let rotation = live.rotation.map(pack_degrees);
            let rotate = (0..2).any(|axis| turned(rotation[axis], self.last_rotation[axis], pace.tuning));
            let turn = rotate.then_some(rotation);
            if riding.vehicle.is_some() {
                self.ride_changes(subject, &live, turn, &mut out);
            } else if let Some(steps) = subject.take_cart_steps().filter(|_| pace.minecart_steps) {
                self.cart_changes(subject, &live, (rotation, turn), (steps, pace.tuning), &mut out);
            } else {
                self.free_changes(subject, &live, (rotation, turn), pace, &mut out);
            }
            self.finish_update(subject, &live, pace.tuning, &mut out);
        }
        self.tick_count += 1;
        if subject.take_sync_velocity() {
            out.push((Audience::TrackersAndSelf, play::set_entity_motion(live.id, live.delta)));
        }
        out
    }

    fn free_changes(
        &mut self,
        subject: &mut dyn Subject,
        live: &Live,
        (rotation, turn): ([i8; 2], Option<[i8; 2]>),
        pace: &Pace,
        out: &mut Vec<(Audience, Vec<u8>)>,
    ) {
        let tuning = pace.tuning;
        self.teleport_delay += 1;
        let path = if pace.stepped { self.take_path(live.position) } else { Vec::new() };
        let offset = [0, 1, 2].map(|axis| live.position[axis] - self.base[axis]);
        let moved = length_squared(offset) >= tuning.position_tolerance;
        let send_position = moved || self.tick_count % tuning.forced_position_period == 0;
        let collisions = subject.collisions();
        let precise = subject.requires_precise_position();
        let motion = self.move_packet(live, &path, turn, send_position, tuning, (collisions, precise));
        if live.needs_sync || pace.track_delta || live.fall_flying {
            let change = [0, 1, 2].map(|axis| live.delta[axis] - self.last_movement[axis]);
            let difference = length_squared(change);
            if difference > tuning.motion_tolerance || difference > 0.0 && length_squared(live.delta) == 0.0 {
                self.last_movement = live.delta;
                let movement = play::set_entity_motion(live.id, live.delta);
                match live.power {
                    Some(power) => {
                        let bundle = [play::bundle_delimiter(), movement, play::projectile_power(live.id, power), play::bundle_delimiter()];
                        out.extend(bundle.map(|packet| (Audience::Trackers, packet)));
                    }
                    None => out.push((Audience::Trackers, movement)),
                }
            }
        }
        if let Some(motion) = motion {
            out.push((Audience::Trackers, motion.packet));
            self.send_dirty_data(subject, out);
            if motion.position {
                self.base = live.position;
            }
            if motion.rotation {
                self.last_rotation = rotation;
            }
            if motion.head {
                self.last_head = pack_degrees(live.head);
            }
        } else {
            self.send_dirty_data(subject, out);
        }
        self.was_riding = false;
    }

    fn cart_changes(
        &mut self,
        subject: &mut dyn Subject,
        live: &Live,
        (rotation, turn): ([i8; 2], Option<[i8; 2]>),
        (steps, tuning): (Vec<play::CartStep>, &Tracking),
        out: &mut Vec<(Audience, Vec<u8>)>,
    ) {
        self.send_dirty_data(subject, out);
        if steps.is_empty() {
            let change = [0, 1, 2].map(|axis| live.delta[axis] - self.last_movement[axis]);
            let offset = [0, 1, 2].map(|axis| live.position[axis] - self.base[axis]);
            let send_position = length_squared(offset) >= tuning.position_tolerance || self.tick_count % tuning.forced_position_period == 0;
            if send_position || turn.is_some() || length_squared(change) > tuning.motion_tolerance {
                let step = play::CartStep { position: live.position, movement: live.delta, rotation: live.rotation.map(pack_degrees), weight: 1.0 };
                out.push((Audience::Trackers, play::move_minecart_along_track(live.id, &[step])));
            }
        } else {
            out.push((Audience::Trackers, play::move_minecart_along_track(live.id, &steps)));
        }
        self.last_rotation = rotation;
        self.base = live.position;
    }

    fn ride_changes(
        &mut self,
        subject: &mut dyn Subject,
        live: &Live,
        turn: Option<[i8; 2]>,
        out: &mut Vec<(Audience, Vec<u8>)>,
    ) {
        if let Some(rotation) = turn {
            out.push((Audience::Trackers, play::move_entity_rot(live.id, rotation, live.on_ground)));
            self.last_rotation = rotation;
        }
        self.clear_steps();
        self.base = live.position;
        self.send_dirty_data(subject, out);
        self.was_riding = true;
    }

    fn finish_update(&mut self, subject: &mut dyn Subject, live: &Live, tuning: &Tracking, out: &mut Vec<(Audience, Vec<u8>)>) {
        let head = pack_degrees(live.head);
        if turned(head, self.last_head, tuning) {
            out.push((Audience::Trackers, play::rotate_head(live.id, head)));
            self.last_head = head;
        }
        subject.clear_needs_sync();
    }

    fn add_step(&mut self, position: [f64; 3]) {
        if self.ticks_since_last_step > 0 {
            self.steps.push((position, self.ticks_since_last_step));
            self.ticks_since_last_step = 0;
        }
    }

    fn take_path(&mut self, position: [f64; 3]) -> Vec<([f64; 3], i32)> {
        self.add_step(position);
        let path = std::mem::take(&mut self.steps);
        self.ticks_since_last_step = 0;
        path
    }

    fn clear_steps(&mut self) {
        self.steps.clear();
        self.ticks_since_last_step = 0;
    }

    fn move_packet(
        &mut self,
        live: &Live,
        path: &[([f64; 3], i32)],
        turn: Option<[i8; 2]>,
        send_position: bool,
        tuning: &Tracking,
        (collisions, precise): (Option<[bool; 2]>, bool),
    ) -> Option<Move> {
        if precise || self.teleport_delay > tuning.forced_sync_period || self.was_riding || self.was_on_ground != live.on_ground {
            self.was_on_ground = live.on_ground;
            self.teleport_delay = 0;
            return Some(position_sync(live, path));
        }
        if !send_position {
            return turn.map(|rotation| Move {
                packet: play::move_entity_rot(live.id, rotation, live.on_ground),
                position: false,
                rotation: true,
                head: false,
            });
        }
        let Some(delta) = encode_delta(self.base, live.position) else {
            return Some(position_sync(live, path));
        };
        if collisions.is_some_and(|collisions| needs_full_precision(collisions, live.position, delta)) {
            return Some(position_sync(live, path));
        }
        let Some(steps) = encode_steps(self.base, path) else {
            return Some(position_sync(live, path));
        };
        let delta = if path.is_empty() { Delta::Linear(delta) } else { Delta::Stepped(&steps, live.needs_sync) };
        Some(if let Some(rotation) = turn {
            Move {
                packet: play::move_entity_pos_rot(live.id, &delta, rotation, live.on_ground),
                position: true,
                rotation: true,
                head: false,
            }
        } else {
            Move {
                packet: play::move_entity_pos(live.id, &delta, live.on_ground),
                position: true,
                rotation: false,
                head: false,
            }
        })
    }

    fn send_dirty_data(&mut self, subject: &mut dyn Subject, out: &mut Vec<(Audience, Vec<u8>)>) {
        if let Some(dirty) = subject.take_dirty_data() {
            self.tracked_data = dirty.pairing;
            out.push((Audience::TrackersAndSelf, dirty.packet));
        }
        if let Some(packet) = subject.take_dirty_attributes() {
            out.push((Audience::TrackersAndSelf, packet));
        }
    }
}

fn encode_steps(base: [f64; 3], path: &[([f64; 3], i32)]) -> Option<Vec<([i16; 3], i32)>> {
    let mut from = base;
    let mut steps = Vec::with_capacity(path.len());
    for &(position, ticks) in path {
        steps.push((encode_delta(from, position)?, ticks));
        from = position;
    }
    Some(steps)
}

fn position_sync(live: &Live, path: &[([f64; 3], i32)]) -> Move {
    let path = if path.is_empty() { Path::Linear(live.position) } else { Path::Stepped(path, live.needs_sync) };
    let [y_rot, x_rot] = live.rotation;
    Move {
        packet: play::entity_position_sync(live.id, &path, [y_rot, x_rot, live.head], live.on_ground),
        position: true,
        rotation: true,
        head: true,
    }
}

fn encode_delta(base: [f64; 3], position: [f64; 3]) -> Option<[i16; 3]> {
    let delta = [0, 1, 2].map(|axis| encode(position[axis]) - encode(base[axis]));
    delta
        .iter()
        .all(|&value| i64::from(i16::MIN) <= value && value <= i64::from(i16::MAX))
        .then(|| delta.map(|value| value as i16))
}

fn needs_full_precision([vertical, horizontal]: [bool; 2], position: [f64; 3], [dx, _, dz]: [i16; 3]) -> bool {
    let lossy = |value: f64| precision_loss(value) != 0.0;
    vertical && (dx != 0 && lossy(position[0]) || dz != 0 && lossy(position[2]))
        || horizontal && (dx != 0 && lossy(position[2]) || dz != 0 && lossy(position[0]))
}

fn precision_loss(value: f64) -> f64 {
    encode(value) as f64 / TRUNCATION_STEPS - value
}

fn encode(value: f64) -> i64 {
    round_double(value * TRUNCATION_STEPS)
}

fn turned(now: i8, last: i8, tuning: &Tracking) -> bool {
    (i32::from(now) - i32::from(last)).abs() >= tuning.rotation_tolerance
}

fn length_squared([x, y, z]: [f64; 3]) -> f64 {
    x * x + y * y + z * z
}

fn next_interval(tick: i32, interval: i32) -> i32 {
    if interval == NO_UPDATE_INTERVAL { 0 } else { tick / interval * interval + interval }
}
