mod generation;
mod holders;
mod players;
mod propagation;
mod queries;
mod reports;
mod rules;
mod saved;
mod simulation;
#[cfg(test)]
mod simulation_parity;
#[cfg(test)]
mod spawn_counter_parity;

pub use saved::{SavedTickets, TICKETS_FILE, load_tickets};
mod status;
mod throttle;
mod tickets;

use std::cell::{Cell, RefCell, RefMut};
use std::collections::BTreeSet;

use super::chunk_stamps::ChunkStamps;
use holders::{Holder, around};
use players::{PlayerTickets, TicketChange};
use propagation::{LevelChange, LevelGraph};
use reports::Reports;
use simulation::SimulationTracker;
use throttle::{Throttle, Throttled};
use tickets::{Ticket, Tickets};

pub use generation::Step;
pub use holders::{FullStatus, Statuses, Stored};
pub use players::PlayerId;
pub use rules::{ChunkRules, KINDS, RULES, TicketKind};
pub use status::ChunkStatus;

pub type ChunkPos = (i32, i32);

fn no_ticket_level() -> i32 {
    i32::from(RULES.max_level) + 1
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Readiness {
    Waiting,
    Ready,
    Unavailable,
}

pub struct ChunkMap {
    tickets: Tickets,
    loading: LevelGraph,
    simulation: SimulationTracker,
    spawn_counter: RefCell<SimulationTracker>,
    players: PlayerTickets,
    staged_throttle: Vec<Throttled>,
    throttle: Throttle,
    staged_simulation: Vec<TicketChange>,
    holders: crate::world::pos_hash::PosMap<ChunkPos, Holder>,
    pending_full: BTreeSet<ChunkPos>,
    task_order: crate::world::pos_hash::PosMap<ChunkPos, u64>,
    next_task: u64,
    demand: crate::world::pos_hash::PosMap<ChunkPos, generation::Demand>,
    sorted_demand: Vec<(u8, ChunkPos, ChunkStatus, Option<ChunkStatus>)>,
    requests: crate::world::pos_hash::PosMap<ChunkPos, ChunkStatus>,
    demand_stale: bool,
    needs_generation: crate::world::pos_hash::PosMap<(ChunkPos, ChunkStatus), bool>,
    far_ready: RefCell<crate::world::pos_hash::PosSet<(ChunkPos, ChunkStatus)>>,
    drops: BTreeSet<ChunkPos>,
    reads: Vec<ChunkPos>,
    steps: Vec<Step>,
    ready: Vec<ChunkPos>,
    levelled: Vec<ChunkPos>,
    reports: Reports,
    dirty: crate::world::pos_hash::PosSet<ChunkPos>,
    can_generate: bool,
    recent: Cell<Option<(ChunkPos, Statuses)>>,
    revision: u64,
    stamps: ChunkStamps,
    ticking_changes: u64,
}

impl ChunkMap {
    pub fn new(view_distance: i32, simulation_distance: i32, can_generate: bool) -> ChunkMap {
        ChunkMap {
            tickets: Tickets::default(),
            loading: LevelGraph::new(RULES.max_level + 1),
            simulation: SimulationTracker::new(RULES.levels.full),
            spawn_counter: RefCell::new(SimulationTracker::new(RULES.view.spawn_distance + 1)),
            players: PlayerTickets::new(view_distance, simulation_distance),
            staged_throttle: Vec::new(),
            throttle: Throttle::default(),
            staged_simulation: Vec::new(),
            holders: Default::default(),
            pending_full: BTreeSet::new(),
            task_order: Default::default(),
            next_task: 0,
            demand: Default::default(),
            sorted_demand: Vec::new(),
            requests: Default::default(),
            demand_stale: false,
            needs_generation: Default::default(),
            far_ready: RefCell::default(),
            drops: BTreeSet::new(),
            reads: Vec::new(),
            steps: Vec::new(),
            ready: Vec::new(),
            levelled: Vec::new(),
            reports: Reports::default(),
            dirty: Default::default(),
            can_generate,
            recent: Cell::new(None),
            revision: 1,
            stamps: ChunkStamps::default(),
            ticking_changes: 0,
        }
    }

    pub fn add_ticket(&mut self, pos: ChunkPos, kind: TicketKind, level: u8) {
        self.add_now(pos, Ticket::new(kind, level));
    }

    pub fn set_forced(&mut self, pos: ChunkPos, forced: bool) -> bool {
        let ticket = Ticket::new(KINDS.forced, RULES.levels.entity_ticking);
        if forced { self.add_now(pos, ticket) } else { self.remove_now(pos, ticket) }
    }

    pub fn forced(&self) -> Vec<ChunkPos> {
        let mut forced = self.tickets.with_kind(KINDS.forced);
        forced.sort_unstable_by_key(|&(x, z)| (z, x as u32));
        forced
    }

    pub fn add_ticket_with_radius(&mut self, pos: ChunkPos, kind: TicketKind, radius: u8) {
        self.add_ticket(pos, kind, RULES.levels.full - radius);
    }

    pub fn remove_ticket_with_radius(&mut self, pos: ChunkPos, kind: TicketKind, radius: u8) {
        self.remove_now(pos, Ticket::new(kind, RULES.levels.full - radius));
    }

    pub fn add_player(&mut self, id: PlayerId, chunk: ChunkPos, ignored: bool) {
        let mut changes = Vec::new();
        self.players.add(id, chunk, ignored, &mut changes);
        self.apply(changes);
    }

    pub fn move_player(&mut self, id: PlayerId, chunk: ChunkPos, ignored: bool) {
        let mut changes = Vec::new();
        self.players.moved(id, chunk, ignored, &mut changes);
        self.apply(changes);
    }

    pub fn remove_player(&mut self, id: PlayerId) {
        let mut changes = Vec::new();
        self.players.remove(id, &mut changes);
        self.apply(changes);
    }

    fn apply(&mut self, changes: Vec<TicketChange>) {
        self.count_spawn_chunks(&changes);
        self.staged_simulation.extend(changes);
    }

    fn count_spawn_chunks(&mut self, changes: &[TicketChange]) {
        let players = &self.players;
        let source = |pos| if players.occupies(pos) { 0 } else { i32::MAX };
        let counter = self.spawn_counter.get_mut();
        for change in changes {
            match change {
                TicketChange::Add(pos, _) => counter.update(*pos, 0, true, &source),
                TicketChange::Remove(pos, _) => counter.update(*pos, i32::MAX, false, &source),
            }
        }
    }

    fn updated_spawn_counter(&self) -> RefMut<'_, SimulationTracker> {
        let players = &self.players;
        let mut counter = self.spawn_counter.borrow_mut();
        counter.run_all_updates(&|pos| if players.occupies(pos) { 0 } else { i32::MAX });
        counter
    }

    pub fn spawn_candidates(&self) -> Vec<ChunkPos> {
        self.updated_spawn_counter().chunks().map(|(pos, _)| pos).collect()
    }

    pub fn is_spawn_candidate(&self, pos: ChunkPos) -> bool {
        self.updated_spawn_counter().level(pos) <= RULES.view.spawn_distance
    }

    pub fn players_nearby(&self, pos: ChunkPos) -> Option<bool> {
        let distance = self.updated_spawn_counter().level(pos);
        let spawn_distance = RULES.view.spawn_distance;
        if f32::from(distance) <= (f32::from(spawn_distance) / std::f32::consts::SQRT_2).floor() {
            Some(true)
        } else if distance > spawn_distance {
            Some(false)
        } else {
            None
        }
    }

    pub fn stage_player_tickets(&mut self) {
        let simulation = std::mem::take(&mut self.staged_simulation);
        self.apply_now(simulation);
        let events = self.players.flush();
        self.staged_throttle.extend(events);
    }

    pub fn set_view_distance(&mut self, distance: i32) -> bool {
        let distance = RULES.clamp_view_distance(distance);
        if distance == self.players.view_distance() {
            return false;
        }
        let events = self.players.set_view_distance(distance);
        self.staged_throttle.extend(events);
        true
    }

    pub fn set_simulation_distance(&mut self, distance: i32) {
        let Some([old, new]) = self.players.set_simulation_distance(distance) else {
            return;
        };
        for pos in self.tickets.with_kind(old.kind) {
            if self.remove_now(pos, old) {
                self.add_now(pos, new);
            }
        }
        for change in &mut self.staged_simulation {
            let (TicketChange::Add(_, ticket) | TicketChange::Remove(_, ticket)) = change;
            *ticket = new;
        }
    }

    fn apply_now(&mut self, changes: Vec<TicketChange>) {
        for change in changes {
            match change {
                TicketChange::Add(pos, ticket) => self.add_now(pos, ticket),
                TicketChange::Remove(pos, ticket) => self.remove_now(pos, ticket),
            };
        }
    }

    fn add_now(&mut self, pos: ChunkPos, ticket: Ticket) -> bool {
        let simulated = self.tickets.lowest_simulating(pos);
        if !self.tickets.add(pos, ticket) {
            return false;
        }
        self.refresh_loading(pos);
        if RULES.ticket_type(ticket.kind).simulates && simulated.is_none_or(|simulated| ticket.level < simulated) {
            self.update_simulation(pos, i32::from(ticket.level), true);
        }
        true
    }

    fn remove_now(&mut self, pos: ChunkPos, ticket: Ticket) -> bool {
        if !self.tickets.remove(pos, ticket) {
            return false;
        }
        self.refresh_loading(pos);
        if RULES.ticket_type(ticket.kind).simulates {
            self.simulation_lost(pos);
        }
        true
    }

    fn refresh_loading(&mut self, pos: ChunkPos) {
        self.loading.set_source(pos, self.tickets.lowest_loading(pos).unwrap_or(RULES.max_level + 1));
    }

    fn simulation_lost(&mut self, pos: ChunkPos) {
        let left = self.tickets.lowest_simulating(pos).map_or(no_ticket_level(), i32::from);
        self.update_simulation(pos, left, false);
    }

    fn run_simulation(&mut self) {
        let tickets = &self.tickets;
        self.simulation.run_all_updates(&|pos| tickets.lowest_simulating(pos).map_or(no_ticket_level(), i32::from));
    }

    fn update_simulation(&mut self, pos: ChunkPos, level: i32, only_decreased: bool) {
        let tickets = &self.tickets;
        self.simulation.update(pos, level, only_decreased, &|pos| tickets.lowest_simulating(pos).map_or(no_ticket_level(), i32::from));
    }

    pub fn purge_tickets(&mut self) {
        let mut tickets = std::mem::take(&mut self.tickets);
        let changed = tickets.purge(|pos| self.holders.get(&pos).is_none_or(|holder| self.is_settled(pos, holder)));
        self.tickets = tickets;
        for (pos, simulated) in changed {
            self.refresh_loading(pos);
            if simulated {
                self.simulation_lost(pos);
            }
        }
    }

    fn is_settled(&self, pos: ChunkPos, holder: &Holder) -> bool {
        let wanted = FullStatus::of_level(holder.level);
        holder.stored != Stored::Reading && (holder.promoted >= wanted || self.readiness(pos) == Readiness::Unavailable)
    }

    pub fn update(&mut self) -> bool {
        let mut changed = false;
        loop {
            changed |= self.update_levels();
            if !self.release_settled() {
                break;
            }
            self.take_throttled();
        }
        changed
    }

    fn update_levels(&mut self) -> bool {
        self.run_simulation();
        let _ = self.updated_spawn_counter();
        let mut changes = Vec::new();
        self.loading.update(&mut changes);
        for change in &changes {
            self.level_changed(change);
        }
        for change in changes.iter().filter(|change| RULES.is_full(change.new)) {
            for neighbour in around(change.pos, 1) {
                self.request_read(neighbour);
            }
        }
        let queued = self.reports.queued();
        if !self.dirty.is_empty() {
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
            self.plan();
        }
        self.schedule_confirmations(queued);
        !changes.is_empty()
    }

    fn forget_recent(&mut self, pos: ChunkPos) {
        self.recent.set(None);
        self.revision += 1;
        self.stamps.mark(pos, self.revision);
    }

    pub fn quiet_since(&self, pos: ChunkPos, revision: u64) -> bool {
        self.stamps.quiet_since(pos, revision)
    }

    pub fn ticking_version(&self) -> (u64, u64) {
        (self.simulation.changes(), self.ticking_changes)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn level_changed(&mut self, &LevelChange { pos, old, new }: &LevelChange) {
        let loaded = RULES.is_loaded(new);
        if !loaded && !RULES.is_loaded(old) {
            return;
        }
        match self.holders.get_mut(&pos) {
            Some(holder) => {
                holder.level = new;
                holder.accessible_since_save |= RULES.is_full(new);
                self.forget_recent(pos);
            }
            None if loaded => {
                self.holders.insert(pos, Holder::new(new));
                self.forget_recent(pos);
            }
            None => return,
        }
        self.level_reported(pos, old, new);
        if loaded {
            self.drops.remove(&pos);
        } else {
            self.drops.insert(pos);
        }
        self.demand_stale = true;
        let waiting = self.holders.get(&pos).is_some_and(|holder| holder.promoted < FullStatus::Full);
        if RULES.is_full(new) && waiting {
            self.pending_full.insert(pos);
            self.next_task += 1;
            self.task_order.insert(pos, self.next_task);
        } else {
            self.pending_full.remove(&pos);
        }
        self.dirty.insert(pos);
    }

    fn request_read(&mut self, pos: ChunkPos) {
        if let Some(holder) = self.holders.get_mut(&pos)
            && holder.stored == Stored::Unread
        {
            holder.stored = Stored::Reading;
            self.reads.push(pos);
        }
    }

    pub fn take_reads(&mut self) -> Vec<ChunkPos> {
        let mut reads = std::mem::take(&mut self.reads);
        reads.sort_by_key(|&pos| (self.level(pos), pos));
        reads
    }

    pub fn read_finished(&mut self, pos: ChunkPos, stored: Stored) -> bool {
        let Some(holder) = self.holders.get_mut(&pos) else {
            return false;
        };
        if holder.stored != Stored::Reading {
            return false;
        }
        holder.stored = stored;
        holder.reached = match stored {
            Stored::Saved(status) => Some(status),
            Stored::Unread | Stored::Reading | Stored::Missing => None,
        };
        holder.persisted = holder.reached;
        let load_radius = RULES.loading.step_to(ChunkStatus::Full).accumulated.radius();
        if !self.requests.is_empty()
            || around(pos, load_radius).any(|other| {
                self.pending_full.contains(&other) && !self.needs_generation.contains_key(&(other, ChunkStatus::Full))
            })
        {
            self.demand_stale = true;
        }
        self.dirty.extend(around(pos, 1));
        true
    }

    pub fn take_ready(&mut self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.ready)
    }

    pub fn take_levelled(&mut self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.levelled)
    }

    pub fn take_drops(&mut self) -> Vec<ChunkPos> {
        let drops = std::mem::take(&mut self.drops);
        let (busy, idle): (Vec<ChunkPos>, Vec<ChunkPos>) =
            drops.into_iter().partition(|pos| self.holders.get(pos).is_some_and(|holder| holder.busy));
        self.drops.extend(busy);
        for pos in &idle {
            if self.holders.remove(pos).is_some_and(|holder| holder.promoted >= FullStatus::BlockTicking) {
                self.ticking_changes += 1;
            }
            self.forget_recent(*pos);
            self.pending_full.remove(pos);
            self.task_order.remove(pos);
            self.demand_stale = true;
        }
        if !idle.is_empty() {
            self.far_ready.get_mut().clear();
        }
        idle
    }
}
