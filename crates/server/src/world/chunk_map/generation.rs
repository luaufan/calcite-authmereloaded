use super::holders::around;
use super::rules::RULES;
use super::status::{ChunkStatus, Pyramid};
use super::{ChunkMap, ChunkPos};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    pub pos: ChunkPos,
    pub status: ChunkStatus,
    pub loading: bool,
}

impl Step {
    fn pyramid(&self) -> &'static Pyramid {
        if self.loading { &RULES.loading } else { &RULES.generation }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Demand {
    level: u8,
    needed: ChunkStatus,
    loaded: Option<ChunkStatus>,
}

impl ChunkMap {
    pub(super) fn plan(&mut self) {
        let requested = self.requests.len();
        let holders = &self.holders;
        self.requests.retain(|pos, &mut status| holders.get(pos).is_some_and(|holder| !holder.reached_at_least(status)));
        self.demand_stale |= self.requests.len() != requested;
        if std::mem::take(&mut self.demand_stale) {
            self.demand = self.work_out_demand();
            self.sorted_demand.clear();
            self.sorted_demand.extend(
                self.demand
                    .iter()
                    .map(|(&pos, demand)| (demand.level, pos, demand.needed, demand.loaded)),
            );
            self.sorted_demand.sort_unstable();
        }
        let covered = self.plan_features();
        let mut reserved: crate::world::pos_hash::PosSet<ChunkPos> = Default::default();
        let mut keep = 0usize;
        for index in 0..self.sorted_demand.len() {
            let entry = self.sorted_demand[index];
            let (_, pos, needed, loaded) = entry;
            let Some(holder) = self.holders.get(&pos) else {
                self.sorted_demand[keep] = entry;
                keep += 1;
                continue;
            };
            if holder.abandoned || holder.reached_at_least(needed) {
                continue;
            }
            self.sorted_demand[keep] = entry;
            keep += 1;
            if !holder.is_read() || holder.busy {
                continue;
            }
            let reached = holder.reached;
            let Some(status) = reached.map_or(Some(ChunkStatus::Empty), ChunkStatus::next) else {
                continue;
            };
            if status == ChunkStatus::Features && covered.contains(&pos) {
                continue;
            }
            let step = Step { pos, status, loading: holder.persisted_at_least(status) };
            if status == ChunkStatus::InitializeLight
                && !step.loading
                && around(pos, 1).any(|other| other != pos && self.wants_features(other))
            {
                continue;
            }
            let touch = touch_radius(&step);
            let gate = if loaded.is_some_and(|loaded| loaded >= status) { step.pyramid() } else { &RULES.generation };
            match self.can_run(&step, gate) {
                Gate::Waiting => {}
                Gate::Blocked => reserved.extend(around(pos, touch)),
                Gate::Ready if around(pos, touch).any(|other| reserved.contains(&other)) => {}
                Gate::Ready => {
                    self.claim(&step);
                    self.steps.push(step);
                }
            }
        }
        self.sorted_demand.truncate(keep);
    }

    fn plan_features(&mut self) -> crate::world::pos_hash::PosSet<ChunkPos> {
        let mut tasks: Vec<(u8, u64, ChunkPos)> = self
            .pending_full
            .iter()
            .filter_map(|pos| Some((self.holders.get(pos)?.level, *self.task_order.get(pos)?, *pos)))
            .collect();
        tasks.sort_unstable();
        let mut covered: crate::world::pos_hash::PosSet<ChunkPos> = Default::default();
        let mut held: crate::world::pos_hash::PosSet<ChunkPos> = Default::default();
        for (_, _, target) in tasks {
            let mut waiting = false;
            for pos in x_then_z(target) {
                if !self.wants_features(pos) || !covered.insert(pos) {
                    continue;
                }
                if waiting || around(pos, 1).any(|other| held.contains(&other)) || !self.features_ready(pos) {
                    waiting = true;
                    held.extend(around(pos, 1));
                    continue;
                }
                let step = Step { pos, status: ChunkStatus::Features, loading: false };
                self.claim(&step);
                self.steps.push(step);
            }
        }
        covered
    }

    fn wants_features(&self, pos: ChunkPos) -> bool {
        let wanted = self.demand.get(&pos).is_some_and(|demand| demand.needed >= ChunkStatus::Features);
        wanted
            && self.holders.get(&pos).is_some_and(|holder| {
                !holder.abandoned && !holder.reached_at_least(ChunkStatus::Features) && !holder.persisted_at_least(ChunkStatus::Features)
            })
    }

    fn features_ready(&self, pos: ChunkPos) -> bool {
        let holder = &self.holders[&pos];
        let next = holder.reached.map_or(Some(ChunkStatus::Empty), ChunkStatus::next);
        holder.is_read()
            && !holder.busy
            && next == Some(ChunkStatus::Features)
            && matches!(self.can_run(&Step { pos, status: ChunkStatus::Features, loading: false }, &RULES.generation), Gate::Ready)
    }

    fn work_out_demand(&mut self) -> crate::world::pos_hash::PosMap<ChunkPos, Demand> {
        let mut targets: Vec<(u8, ChunkPos)> = self
            .pending_full
            .iter()
            .filter_map(|&pos| self.holders.get(&pos).map(|holder| (holder.level, pos)))
            .collect();
        targets.sort_unstable();
        let mut wanted: crate::world::pos_hash::PosMap<ChunkPos, Demand> = Default::default();
        let requests: Vec<(ChunkPos, ChunkStatus)> = self.requests.iter().map(|(&pos, &status)| (pos, status)).collect();
        let requested = requests.into_iter().map(|(target, status)| (self.level(target), target, status));
        let full = targets.into_iter().map(|(level, target)| (level, target, ChunkStatus::Full));
        let all: Vec<(u8, ChunkPos, ChunkStatus)> = full.chain(requested).collect();
        let tasks: crate::world::pos_hash::PosSet<(ChunkPos, ChunkStatus)> = all.iter().map(|&(_, target, status)| (target, status)).collect();
        self.needs_generation.retain(|task, _| tasks.contains(task));
        let mut full_gen: Vec<(u8, ChunkPos)> = Vec::new();
        for (level, target, status) in all {
            if !self.can_generate || !self.read_around(target, status) {
                continue;
            }
            let generating = self.needs_generation(target, status);
            if generating && status == ChunkStatus::Full {
                full_gen.push((level, target));
            } else {
                self.demand_steps(&mut wanted, (level, target, status), generating);
            }
        }
        if !full_gen.is_empty() {
            let accumulated = &RULES.generation.step_to(ChunkStatus::Full).accumulated;
            let radius = accumulated.radius();
            let mut horiz: crate::world::pos_hash::PosMap<ChunkPos, (i32, u8)> =
                crate::world::pos_hash::PosMap::with_capacity_and_hasher(full_gen.len() * 2, Default::default());
            for (level, (tx, tz)) in full_gen {
                for dx in -radius..=radius {
                    let dist = dx.abs();
                    let entry = horiz.entry((tx + dx, tz)).or_insert((dist, level));
                    if dist < entry.0 {
                        entry.0 = dist;
                    }
                    if level < entry.1 {
                        entry.1 = level;
                    }
                }
            }
            wanted.reserve(horiz.len() * 2);
            for ((x, tz), (min_dx, level)) in horiz {
                for dz in -radius..=radius {
                    let distance = min_dx.max(dz.abs());
                    let needed = if distance == 0 { ChunkStatus::Full } else { accumulated.at(distance).expect("dense pyramid") };
                    let pos = (x, tz + dz);
                    let entry = wanted.entry(pos).or_insert(Demand { level, needed, loaded: None });
                    if level < entry.level {
                        entry.level = level;
                    }
                    if needed > entry.needed {
                        entry.needed = needed;
                    }
                }
            }
            for &pos in wanted.keys() {
                self.request_read(pos);
            }
        }
        wanted
    }

    fn needs_generation(&mut self, target: ChunkPos, status: ChunkStatus) -> bool {
        if let Some(&decided) = self.needs_generation.get(&(target, status)) {
            return decided;
        }
        let decided = !self.loads_without_generation(target, status);
        self.needs_generation.insert((target, status), decided);
        decided
    }

    fn read_around(&mut self, target: ChunkPos, status: ChunkStatus) -> bool {
        let loading = RULES.loading.step_to(status).accumulated.radius();
        for pos in around(target, loading) {
            self.request_read(pos);
        }
        around(target, loading).all(|pos| self.holders.get(&pos).is_some_and(|holder| holder.is_read()))
    }

    fn demand_steps(
        &mut self,
        wanted: &mut crate::world::pos_hash::PosMap<ChunkPos, Demand>,
        (level, target, status): (u8, ChunkPos, ChunkStatus),
        generating: bool,
    ) {
        let pyramid = if generating { &RULES.generation } else { &RULES.loading };
        let accumulated = &pyramid.step_to(status).accumulated;
        for pos in around(target, accumulated.radius()) {
            let distance = (pos.0 - target.0).abs().max((pos.1 - target.1).abs());
            let Some(needed) = (if distance == 0 { Some(status) } else { accumulated.at(distance) }) else {
                continue;
            };
            self.request_read(pos);
            let loaded = (!generating).then_some(needed);
            let entry = wanted.entry(pos).or_insert(Demand { level, needed, loaded });
            *entry = Demand { level: entry.level.min(level), needed: entry.needed.max(needed), loaded: entry.loaded.max(loaded) };
        }
    }

    fn loads_without_generation(&self, target: ChunkPos, status: ChunkStatus) -> bool {
        let loading = &RULES.loading.step_to(status).accumulated;
        around(target, loading.radius()).all(|pos| {
            let distance = (pos.0 - target.0).abs().max((pos.1 - target.1).abs());
            let needed = if distance == 0 { Some(status) } else { loading.at(distance) };
            needed.is_some_and(|needed| self.holders.get(&pos).is_some_and(|holder| holder.persisted_at_least(needed)))
        })
    }

    fn can_run(&self, planned: &Step, gate: &Pyramid) -> Gate {
        let (pos, status) = (planned.pos, planned.status);
        let step = gate.step_to(status);
        let reach = step.direct.radius().max(planned.pyramid().step_to(status).write_radius);
        let touch = touch_radius(planned);
        let near = touch.max(1).min(reach);
        let mut busy = false;
        for other in around(pos, near) {
            let distance = (other.0 - pos.0).abs().max((other.1 - pos.1).abs());
            let Some(holder) = self.holders.get(&other) else {
                return Gate::Waiting;
            };
            let needed = if distance == 0 { None } else { step.direct.at(distance) };
            if !needed.is_none_or(|needed| holder.reached_at_least(needed)) {
                return Gate::Waiting;
            }
            busy |= distance <= touch && holder.busy;
        }
        if reach > near && !self.far_ready.borrow().contains(&(pos, status)) {
            let far = around(pos, reach).all(|other| {
                let distance = (other.0 - pos.0).abs().max((other.1 - pos.1).abs());
                distance <= near
                    || step.direct.at(distance).is_none_or(|needed| {
                        self.holders.get(&other).is_some_and(|holder| holder.reached_at_least(needed))
                    })
            });
            if !far {
                return Gate::Waiting;
            }
            self.far_ready.borrow_mut().insert((pos, status));
        }
        if busy { Gate::Blocked } else { Gate::Ready }
    }

    fn claim(&mut self, step: &Step) {
        let radius = step.pyramid().step_to(step.status).write_radius;
        for other in around(step.pos, radius) {
            if let Some(holder) = self.holders.get_mut(&other) {
                holder.busy = true;
            }
        }
    }

    pub fn take_steps(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.steps)
    }

    pub fn step_finished(&mut self, step: Step, persisted: ChunkStatus) {
        self.release(step);
        if let Some(holder) = self.holders.get_mut(&step.pos) {
            holder.reached = Some(step.status);
            holder.persisted = Some(persisted.max(step.status));
        }
    }

    pub fn step_abandoned(&mut self, step: Step) {
        self.release(step);
        if let Some(holder) = self.holders.get_mut(&step.pos) {
            holder.abandoned = true;
        }
    }

    fn release(&mut self, step: Step) {
        let pos = step.pos;
        let radius = step.pyramid().step_to(step.status).write_radius;
        for other in around(pos, radius) {
            if let Some(holder) = self.holders.get_mut(&other) {
                holder.busy = false;
            }
        }
        self.dirty.extend(around(pos, 1));
    }
}

enum Gate {
    Waiting,
    Blocked,
    Ready,
}

fn touch_radius(planned: &Step) -> i32 {
    let step = planned.pyramid().step_to(planned.status);
    let reads_lent_neighbours = planned.status == ChunkStatus::Biomes;
    let reads = if reads_lent_neighbours { 0 } else { step.direct.radius_of(ChunkStatus::NoiseBiomes) };
    step.write_radius.max(reads)
}

fn x_then_z((x, z): ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (x - 1..=x + 1).flat_map(move |x| (z - 1..=z + 1).map(move |z| (x, z)))
}
