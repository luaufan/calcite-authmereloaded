
use calcite_math::JavaFloat;
use crate::outbox::Outbox;
use calcite_protocol::play;


use crate::config::Play;
use crate::game::send;
use crate::messages::Command;
use crate::world::World;
use crate::world::chunk_map::RULES;

const NEIGHBOR_BUFFER: i64 = 2;
const VIEW_BUFFER: i64 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct View {
    center: (i32, i32),
    distance: i32,
}

impl View {
    fn contains(self, chunk: (i32, i32)) -> bool {
        self.within(chunk, NEIGHBOR_BUFFER)
    }

    pub fn in_view_distance(self, chunk: (i32, i32)) -> bool {
        self.within(chunk, VIEW_BUFFER)
    }

    fn within(self, (x, z): (i32, i32), buffer: i64) -> bool {
        let delta = |offset: i32| (i64::from(offset).abs() - buffer).max(0);
        let dx = delta(x - self.center.0);
        let dz = delta(z - self.center.1);
        dx * dx + dz * dz < i64::from(self.distance) * i64::from(self.distance)
    }

    fn reach(self) -> i32 {
        self.distance + 1
    }

    fn overlaps(self, other: View) -> bool {
        let gap = self.reach() + other.reach();
        (self.center.0 - other.center.0).abs() <= gap && (self.center.1 - other.center.1).abs() <= gap
    }

    fn each(self) -> impl Iterator<Item = (i32, i32)> {
        let reach = self.reach();
        let (center_x, center_z) = self.center;
        (center_x - reach..=center_x + reach)
            .flat_map(move |x| (center_z - reach..=center_z + reach).map(move |z| (x, z)))
            .filter(move |&position| self.contains(position))
    }
}

pub fn view_distance(requested: i8, server_distance: i32) -> i32 {
    let server = RULES.clamp_view_distance(server_distance);
    i32::from(requested).clamp(RULES.view.min_distance, server)
}

pub struct ChunkView {
    view: Option<View>,
    pending: crate::world::pos_hash::PosSet<(i32, i32)>,
    desired: f32,
    quota: f32,
    unacknowledged: i32,
    max_unacknowledged: i32,
}

impl ChunkView {
    pub fn new(settings: &Play) -> ChunkView {
        ChunkView {
            view: None,
            pending: Default::default(),
            desired: settings.start_chunks_per_tick,
            quota: 0.0,
            unacknowledged: 0,
            max_unacknowledged: 1,
        }
    }

    pub fn update(
        &mut self,
        world: &World,
        level: usize,
        (center, distance): ((i32, i32), i32),
        alive: bool,
        commands: &Outbox,
    ) -> bool {
        let next = View { center, distance };
        if self.view == Some(next) {
            return false;
        }
        if self.view.is_none_or(|old| old.center != center) {
            send(commands, play::set_chunk_cache_center(center.0, center.1));
        }
        let (leaving, entering): (Vec<_>, Vec<_>) = match self.view {
            Some(old) if old.overlaps(next) => {
                let min_x = (old.center.0 - old.reach()).min(next.center.0 - next.reach());
                let max_x = (old.center.0 + old.reach()).max(next.center.0 + next.reach());
                let min_z = (old.center.1 - old.reach()).min(next.center.1 - next.reach());
                let max_z = (old.center.1 + old.reach()).max(next.center.1 + next.reach());
                let area = (min_x..=max_x).flat_map(|x| (min_z..=max_z).map(move |z| (x, z)));
                let changed: Vec<_> = area.filter(|&chunk| old.contains(chunk) != next.contains(chunk)).collect();
                changed.into_iter().partition(|&chunk| old.contains(chunk))
            }
            Some(old) => (old.each().collect(), next.each().collect()),
            None => (Vec::new(), next.each().collect()),
        };
        for (x, z) in leaving {
            if !self.pending.remove(&(x, z)) && alive {
                send(commands, play::forget_level_chunk(x, z));
            }
        }
        for (x, z) in entering {
            if world.is_sendable(level, x, z) {
                self.pending.insert((x, z));
            }
        }
        self.view = Some(next);
        true
    }

    pub fn chunk_ready(&mut self, chunk: (i32, i32)) {
        if self.view.is_some_and(|view| view.contains(chunk)) {
            self.pending.insert(chunk);
        }
    }

    pub fn forget_all(&mut self) {
        self.view = None;
        self.pending.clear();
    }

    pub fn view(&self) -> Option<View> {
        self.view
    }

    pub fn tracked(&self) -> Vec<(i32, i32)> {
        self.view.into_iter().flat_map(View::each).filter(|&chunk| !self.pending.contains(&chunk)).collect()
    }

    pub fn tracks(&self, chunk: (i32, i32)) -> bool {
        self.view.is_some_and(|view| view.contains(chunk)) && !self.pending.contains(&chunk)
    }

    pub fn send_next(
        &mut self,
        world: &mut World,
        level: usize,
        player_chunk: (i32, i32),
        commands: &Outbox,
        sent: &mut dyn FnMut((i32, i32)),
    ) {
        if self.unacknowledged >= self.max_unacknowledged {
            return;
        }
        self.quota = (self.quota + self.desired).min(self.desired.max(1.0));
        if self.quota < 1.0 || self.pending.is_empty() {
            return;
        }
        let distance = |&(x, z): &(i32, i32)| {
            let dx = i64::from(x) - i64::from(player_chunk.0);
            let dz = i64::from(z) - i64::from(player_chunk.1);
            (dx * dx + dz * dz, x, z)
        };
        let mut batch: Vec<(i32, i32)> = self.pending.iter().copied().collect();
        batch.sort_unstable_by_key(distance);
        batch.truncate(self.quota.floor() as usize);
        let packets: Vec<_> = batch
            .iter()
            .filter_map(|&(x, z)| world.chunk_packet(level, x, z).map(|packet| ((x, z), packet)))
            .collect();
        for (position, _) in &packets {
            self.pending.remove(position);
        }
        if packets.is_empty() {
            return;
        }
        self.unacknowledged += 1;
        send(commands, play::chunk_batch_start());
        for (position, packet) in &packets {
            let _ = commands.send(Command::SendShared(packet.clone()));
            sent(*position);
        }
        send(commands, play::chunk_batch_finished(packets.len() as i32));
        self.quota -= packets.len() as f32;
    }

    pub fn acknowledged(&mut self, rate: f32, settings: &Play) {
        self.unacknowledged = (self.unacknowledged - 1).max(0);
        self.desired = if rate.is_nan() {
            settings.min_chunks_per_tick
        } else {
            rate.java_clamp(settings.min_chunks_per_tick, settings.max_chunks_per_tick)
        };
        if self.unacknowledged == 0 {
            self.quota = 1.0;
        }
        self.max_unacknowledged = settings.max_unacknowledged_batches;
    }
}
