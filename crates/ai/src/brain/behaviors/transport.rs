use crate::brain::behavior::{Conditions, Task};
use crate::brain::behaviors::utils::set_walk_and_look_target_memories;
use crate::brain::keys::{LOOK_TARGET, TRANSPORT_ITEMS_COOLDOWN_TICKS, UNREACHABLE_TRANSPORT_BLOCK_POSITIONS, VISITED_BLOCK_POSITIONS};
use crate::brain::kinds::MemoryKind;
use crate::brain::memory::{GlobalPos, Memory, MemoryStatus, PositionTracker, Positions};
use crate::brain::view::BrainMob;
use crate::controls::Controlled;

pub const TARGET_INTERACTION_TIME: i32 = 60;
const VISITED_MEMORY_TIME: i64 = 6000;
const TRANSPORTED_MAX_STACK: i32 = 16;
const MAX_VISITED: usize = 10;
const MAX_UNREACHABLE: usize = 50;
const PASSENGER_SEARCH_DISTANCE: i32 = 1;
const IDLE_COOLDOWN: i32 = 140;
const QUEUING_DISTANCE: f64 = 3.0;
const INTERACTING_DISTANCE: f64 = 0.5;
const PATH_END_INTERACTING_DISTANCE: f64 = 1.0;
const CONTINUE_INTERACTING_DISTANCE: f64 = 2.0;
const CHUNK_SIZE: i32 = 16;

const CONDITIONS: [(MemoryKind, MemoryStatus); 4] = [
    (MemoryKind::VisitedBlockPositions, MemoryStatus::Registered),
    (MemoryKind::UnreachableTransportBlockPositions, MemoryStatus::Registered),
    (MemoryKind::TransportItemsCooldownTicks, MemoryStatus::ValueAbsent),
    (MemoryKind::IsPanicking, MemoryStatus::ValueAbsent),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    PickupItem,
    PickupNoItem,
    PlaceItem,
    PlaceNoItem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Travelling,
    Queuing,
    Interacting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransportTarget {
    pub pos: [i32; 3],
    pub state: u32,
    pub entity: u64,
    pub source: bool,
    pub destination: bool,
    pub locked: bool,
}

pub trait TransportView: BrainMob {
    fn picking_up_items(&self) -> bool;

    fn chest_entities_near(&self, center: [i32; 2], radius: i32) -> Vec<[i32; 3]>;

    fn transport_target_at(&self, pos: [i32; 3]) -> Option<TransportTarget>;

    fn connected_targets(&self, target: &TransportTarget) -> Vec<TransportTarget>;

    fn target_container(&self, target: &TransportTarget) -> Option<Vec<[i32; 3]>>;

    fn target_unchanged(&self, target: &TransportTarget) -> bool;

    fn chest_blocked(&self, pos: [i32; 3]) -> bool;

    fn path_finished(&self) -> bool;

    fn transport_path_end(&mut self, target: [i32; 3]) -> Option<Option<[i32; 3]>>;

    fn middle_of(&self, bottom: [f64; 3]) -> [f64; 3];

    fn within_target_distance(&self, target: &TransportTarget, distance: f64, from: [f64; 3]) -> bool;

    fn sees_any_side(&self, target: [i32; 3], from: [f64; 3]) -> bool;

    fn is_passenger(&self) -> bool;

    fn container_empty(&self, container: &[[i32; 3]]) -> bool;

    fn container_has_held_item(&self, container: &[[i32; 3]]) -> bool;

    fn pick_up_items(&mut self, container: &[[i32; 3]], max_count: i32);

    fn put_down_items(&mut self, container: &[[i32; 3]]) -> bool;

    fn set_horizontal_delta_zero(&mut self);

    fn set_path_below_surface(&mut self, allowed: bool);

    fn on_start_travelling(&mut self);

    fn on_target_interaction(&mut self, interaction: Interaction, target: &TransportTarget, ticks: i32);

    fn should_queue_for(&self, target: &TransportTarget) -> bool;
}

pub struct TransportItems {
    speed: f32,
    horizontal: i32,
    vertical: i32,
    target: Option<TransportTarget>,
    phase: Phase,
    interaction: Option<Interaction>,
    ticks: i32,
}

impl TransportItems {
    pub fn new(speed: f32, horizontal: i32, vertical: i32) -> TransportItems {
        TransportItems { speed, horizontal, vertical, target: None, phase: Phase::Travelling, interaction: None, ticks: 0 }
    }

    fn horizontal<C: TransportView>(&self, mob: &C) -> i32 {
        if mob.is_passenger() { PASSENGER_SEARCH_DISTANCE } else { self.horizontal }
    }

    fn vertical<C: TransportView>(&self, mob: &C) -> i32 {
        if mob.is_passenger() { PASSENGER_SEARCH_DISTANCE } else { self.vertical }
    }

    fn update_invalid_target<C: TransportView>(&mut self, mob: &mut C) -> bool {
        if self.has_valid_target(mob) {
            return false;
        }
        self.stop_targeting(mob);
        match self.transport_target(mob) {
            Some(target) => {
                let pos = target.pos;
                self.target = Some(target);
                self.start_travelling(mob);
                self.set_visited(mob, pos);
            }
            None => self.enter_cooldown(mob),
        }
        true
    }

    fn on_queuing<C: TransportView>(&mut self, target: &TransportTarget, mob: &mut C) {
        if !another_mob_interacting(mob, target) {
            self.phase = Phase::Travelling;
            self.walk_towards_target(mob);
        }
    }

    fn on_travel_to_target<C: TransportView>(&mut self, target: &TransportTarget, mob: &mut C) {
        let center = mob.middle_of(mob.position());
        if mob.within_target_distance(target, QUEUING_DISTANCE, center) && another_mob_interacting(mob, target) {
            stop_in_place(mob);
            self.phase = Phase::Queuing;
        } else if mob.within_target_distance(target, interaction_range(mob), center) {
            if let Some(container) = mob.target_container(target) {
                self.interaction = Some(reached_interaction(mob, &container));
                self.phase = Phase::Interacting;
            } else {
                self.stop_targeting(mob);
            }
        } else {
            self.walk_towards_target(mob);
        }
    }

    fn on_reached_target<C: TransportView>(&mut self, target: &TransportTarget, mob: &mut C) {
        let center = mob.middle_of(mob.position());
        if !mob.within_target_distance(target, CONTINUE_INTERACTING_DISTANCE, center) {
            self.start_travelling(mob);
            return;
        }
        self.ticks += 1;
        mob.memories_mut().set(LOOK_TARGET, PositionTracker::Block(target.pos));
        stop_in_place(mob);
        if let Some(interaction) = self.interaction {
            mob.on_target_interaction(interaction, target, self.ticks);
        }
        if self.ticks >= TARGET_INTERACTION_TIME {
            if let Some(container) = mob.target_container(target) {
                self.finish_interaction(&container, mob);
                self.start_travelling(mob);
            } else {
                self.stop_targeting(mob);
            }
        }
    }

    fn finish_interaction<C: TransportView>(&mut self, container: &[[i32; 3]], mob: &mut C) {
        if mob.picking_up_items() {
            if mob.container_empty(container) {
                self.stop_targeting(mob);
            } else {
                mob.pick_up_items(container, TRANSPORTED_MAX_STACK);
                self.clear_memories(mob);
            }
        } else if mob.container_empty(container) || mob.container_has_held_item(container) {
            if mob.put_down_items(container) {
                self.clear_memories(mob);
            } else {
                self.stop_targeting(mob);
            }
        } else {
            self.stop_targeting(mob);
        }
    }

    fn walk_towards_target<C: TransportView>(&self, mob: &mut C) {
        if let Some(target) = &self.target {
            let me = mob.me();
            set_walk_and_look_target_memories(mob, me, PositionTracker::Block(target.pos), self.speed, 0);
        }
    }

    fn start_travelling<C: TransportView>(&mut self, mob: &mut C) {
        mob.on_start_travelling();
        self.phase = Phase::Travelling;
        self.interaction = None;
        self.ticks = 0;
    }

    fn transport_target<C: TransportView>(&self, mob: &mut C) -> Option<TransportTarget> {
        let block = mob.block_position();
        let (horizontal, vertical) = (self.horizontal(mob), self.vertical(mob));
        let dimension = mob.dimension();
        let visited = positions(mob, VISITED_BLOCK_POSITIONS);
        let unreachable = positions(mob, UNREACHABLE_TRANSPORT_BLOCK_POSITIONS);
        let center = [block[0] >> 4, block[2] >> 4];
        let radius = horizontal.div_euclid(CHUNK_SIZE) + 1;
        let position = mob.position();
        let mut found = None;
        let mut closest = f64::from(f32::MAX);
        for pos in mob.chest_entities_near(center, radius) {
            let distance = dist_to_center_sqr(pos, position);
            if distance >= closest {
                continue;
            }
            let inside = (0..3).all(|axis| (pos[axis] - block[axis]).abs() <= if axis == 1 { vertical } else { horizontal });
            if !inside {
                continue;
            }
            let Some(target) = mob.transport_target_at(pos) else {
                continue;
            };
            let seen = |pos: [i32; 3]| {
                let global = GlobalPos { dimension: dimension.clone(), pos };
                visited.contains(&global) || unreachable.contains(&global)
            };
            let already_visited = mob.connected_targets(&target).iter().any(|connected| seen(connected.pos));
            if wanted(mob, &target) && !already_visited && !target.locked {
                found = Some(target);
                closest = distance;
            }
        }
        found
    }

    fn has_valid_target<C: TransportView>(&mut self, mob: &mut C) -> bool {
        let Some(target) = self.target.clone() else {
            return false;
        };
        let valid_type = wanted(mob, &target) && mob.target_unchanged(&target);
        if !valid_type || mob.chest_blocked(target.pos) {
            return false;
        }
        if self.phase != Phase::Travelling || valid_travelling_path(mob, &target) {
            return true;
        }
        self.mark_unreachable(mob, target.pos);
        false
    }

    fn set_visited<C: TransportView>(&mut self, mob: &mut C, pos: [i32; 3]) {
        let mut visited = positions(mob, VISITED_BLOCK_POSITIONS);
        add_position(&mut visited, GlobalPos { dimension: mob.dimension(), pos });
        if visited.len() > MAX_VISITED {
            self.enter_cooldown(mob);
        } else {
            mob.memories_mut().set_with_expiry(VISITED_BLOCK_POSITIONS, Positions(visited), VISITED_MEMORY_TIME);
        }
    }

    fn mark_unreachable<C: TransportView>(&mut self, mob: &mut C, pos: [i32; 3]) {
        let global = GlobalPos { dimension: mob.dimension(), pos };
        let mut visited = positions(mob, VISITED_BLOCK_POSITIONS);
        visited.retain(|visited| *visited != global);
        let mut unreachable = positions(mob, UNREACHABLE_TRANSPORT_BLOCK_POSITIONS);
        add_position(&mut unreachable, global);
        if unreachable.len() > MAX_UNREACHABLE {
            self.enter_cooldown(mob);
        } else {
            mob.memories_mut().set_with_expiry(VISITED_BLOCK_POSITIONS, Positions(visited), VISITED_MEMORY_TIME);
            mob.memories_mut().set_with_expiry(UNREACHABLE_TRANSPORT_BLOCK_POSITIONS, Positions(unreachable), VISITED_MEMORY_TIME);
        }
    }

    fn stop_targeting<C: TransportView>(&mut self, mob: &mut C) {
        self.ticks = 0;
        self.target = None;
        mob.stop_navigation();
        mob.memories_mut().erase(MemoryKind::WalkTarget);
    }

    fn clear_memories<C: TransportView>(&mut self, mob: &mut C) {
        self.stop_targeting(mob);
        mob.memories_mut().erase(MemoryKind::VisitedBlockPositions);
        mob.memories_mut().erase(MemoryKind::UnreachableTransportBlockPositions);
    }

    fn enter_cooldown<C: TransportView>(&mut self, mob: &mut C) {
        self.stop_targeting(mob);
        mob.memories_mut().set(TRANSPORT_ITEMS_COOLDOWN_TICKS, IDLE_COOLDOWN);
        mob.memories_mut().erase(MemoryKind::VisitedBlockPositions);
        mob.memories_mut().erase(MemoryKind::UnreachableTransportBlockPositions);
    }

    fn stop_behavior<C: TransportView>(&mut self, mob: &mut C) {
        self.start_travelling(mob);
        mob.set_path_below_surface(false);
    }
}

fn positions<C: TransportView>(mob: &C, memory: Memory<Positions>) -> Vec<GlobalPos> {
    mob.memories().get(memory).map(|positions| positions.0.clone()).unwrap_or_default()
}

fn add_position(positions: &mut Vec<GlobalPos>, pos: GlobalPos) {
    if !positions.contains(&pos) {
        positions.push(pos);
    }
}

fn dist_to_center_sqr(pos: [i32; 3], position: [f64; 3]) -> f64 {
    (0..3).map(|axis| f64::from(pos[axis]) + 0.5 - position[axis]).map(|delta| delta * delta).sum()
}

fn wanted<C: TransportView>(mob: &C, target: &TransportTarget) -> bool {
    if mob.picking_up_items() { target.source } else { target.destination }
}

fn interaction_range<C: TransportView>(mob: &C) -> f64 {
    if mob.path_finished() { PATH_END_INTERACTING_DISTANCE } else { INTERACTING_DISTANCE }
}

fn valid_travelling_path<C: TransportView>(mob: &mut C, target: &TransportTarget) -> bool {
    let path = mob.transport_path_end(target.pos);
    let bottom = match path {
        Some(Some([x, y, z])) => [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5],
        _ => mob.position(),
    };
    let from = mob.middle_of(bottom);
    let can_reach = mob.within_target_distance(target, interaction_range(mob), from);
    let not_yet_created = path.is_none() && !can_reach;
    not_yet_created || can_reach && mob.sees_any_side(target.pos, from)
}

fn another_mob_interacting<C: TransportView>(mob: &C, target: &TransportTarget) -> bool {
    mob.connected_targets(target).iter().any(|connected| mob.should_queue_for(connected))
}

fn reached_interaction<C: TransportView>(mob: &C, container: &[[i32; 3]]) -> Interaction {
    if mob.picking_up_items() {
        if mob.container_empty(container) { Interaction::PickupNoItem } else { Interaction::PickupItem }
    } else if mob.container_empty(container) || mob.container_has_held_item(container) {
        Interaction::PlaceItem
    } else {
        Interaction::PlaceNoItem
    }
}

fn stop_in_place<C: TransportView>(mob: &mut C) {
    mob.stop_navigation();
    let (body, _) = mob.parts();
    body.set_xxa(0.0);
    body.set_yya(0.0);
    body.set_speed(0.0);
    mob.set_horizontal_delta_zero();
}

impl<C: TransportView> Task<C> for TransportItems {
    fn entry_condition(&self) -> &Conditions {
        &CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        !mob.leashed()
    }

    fn start(&mut self, mob: &mut C, _time: i64) {
        mob.set_path_below_surface(true);
    }

    fn can_still_use(&mut self, mob: &mut C, _time: i64) -> bool {
        !mob.memories().has(MemoryKind::TransportItemsCooldownTicks) && !mob.memories().has(MemoryKind::IsPanicking) && !mob.leashed()
    }

    fn times_out(&self) -> bool {
        false
    }

    fn tick(&mut self, mob: &mut C, _time: i64) {
        let updated = self.update_invalid_target(mob);
        let Some(target) = self.target.clone() else {
            self.stop_behavior(mob);
            return;
        };
        if updated {
            return;
        }
        if self.phase == Phase::Queuing {
            self.on_queuing(&target, mob);
        }
        if self.phase == Phase::Travelling {
            self.on_travel_to_target(&target, mob);
        }
        if self.phase == Phase::Interacting {
            self.on_reached_target(&target, mob);
        }
    }

    fn stop(&mut self, mob: &mut C, _time: i64) {
        self.stop_behavior(mob);
    }
}
