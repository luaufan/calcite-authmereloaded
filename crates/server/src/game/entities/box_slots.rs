use std::cell::Cell;

use super::Entities;
use super::cells::Footprint;
use super::entity::{Behavior, Entity};
use super::mob::requires_custom_persistence;
use super::pushing::Bulk;
use crate::physics::Aabb;

pub const NO_SLOT: u32 = u32::MAX;
const NO_GROUP: u32 = u32::MAX;
const UNSURE: Aabb = Aabb { min: [f64::NAN; 3], max: [f64::NAN; 3] };
const EMPTY: Aabb = Aabb { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

#[derive(Clone, Copy)]
pub struct Spot {
    pub position: [f64; 3],
    pub carrying: bool,
}

impl Spot {
    fn of(entity: &Entity) -> Spot {
        Spot { position: entity.body.position, carrying: !entity.passengers.is_empty() }
    }
}

#[derive(Clone, Copy)]
pub struct Facts {
    pub gone: bool,
    pub mob: bool,
    pub stays: bool,
    pub steady: bool,
}

impl Facts {
    fn of(entity: &Entity) -> Facts {
        let (mob, stays, settled) = match &entity.behavior {
            Behavior::Mob(mob) => (true, mob.persistence_required || requires_custom_persistence(entity), !mob.living.effects_dirty),
            Behavior::Frame(_) => (false, false, false),
            _ => (false, false, true),
        };
        let unsent = entity.data.is_dirty() || entity.body.needs_sync || entity.body.sync_position || entity.sync_velocity;
        Facts { gone: entity.removed, mob, stays, steady: settled && !unsent && entity.passengers.is_empty() }
    }
}

#[derive(Clone, Copy)]
enum Reach {
    Unknown,
    Gone,
    Area(Aabb),
}

const NO_POSITION: u16 = u16::MAX;
const FULL_REBUILD: u64 = u64::MAX;

#[derive(Default)]
pub struct Reaches {
    slots: Vec<Cell<Reach>>,
    spots: Vec<Cell<Option<(i32, Spot)>>>,
    stirs: Cell<u64>,
    facts: Vec<Cell<Option<(i32, Facts)>>>,
    bulks: Vec<Cell<Option<(i32, Bulk)>>>,
    groups: Vec<Cell<u32>>,
    positions: Vec<Cell<u16>>,
    bounds: Vec<Cell<Aabb>>,
    footprints: Vec<Cell<Footprint>>,
    dirty: Vec<Cell<u64>>,
    free: Vec<u32>,
}

impl Reaches {
    pub fn claim(&mut self) -> u32 {
        if let Some(slot) = self.free.pop() {
            return slot;
        }
        self.slots.push(Cell::new(Reach::Unknown));
        self.spots.push(Cell::new(None));
        self.facts.push(Cell::new(None));
        self.bulks.push(Cell::new(None));
        self.groups.push(Cell::new(NO_GROUP));
        self.positions.push(Cell::new(NO_POSITION));
        self.footprints.push(Cell::new(Footprint::NONE));
        (self.slots.len() - 1) as u32
    }

    pub fn release(&mut self, slot: u32) {
        if let Some(cell) = self.slots.get(slot as usize) {
            cell.set(Reach::Unknown);
            self.spots[slot as usize].set(None);
            self.stir();
            self.facts[slot as usize].set(None);
            self.bulks[slot as usize].set(None);
            self.groups[slot as usize].set(NO_GROUP);
            self.positions[slot as usize].set(NO_POSITION);
            self.footprints[slot as usize].set(Footprint::NONE);
            self.free.push(slot);
        }
    }

    fn stir(&self) {
        self.stirs.set(self.stirs.get() + 1);
    }

    pub fn lent<'a>(&self, entity: &'a mut Entity) -> &'a mut Entity {
        self.forget(entity.slot);
        entity
    }

    pub fn settle(&self, entity: &Entity) {
        self.unlist(entity.slot);
        if let Some(cell) = self.slots.get(entity.slot as usize) {
            let reach = if entity.removed { Reach::Gone } else { Reach::Area(entity.bounding_box()) };
            cell.set(reach);
            self.facts[entity.slot as usize].set(Some((entity.id, Facts::of(entity))));
            if !entity.removed {
                self.spots[entity.slot as usize].set(Some((entity.id, Spot::of(entity))));
                self.stir();
            }
            self.widen(entity.slot, reach);
            if let Reach::Area(area) = reach
                && !self.footprint(entity.slot).holds(&Footprint::of(&area, entity.section))
            {
                self.mark_stale(entity.slot);
            }
        }
    }

    pub fn forget(&self, slot: u32) {
        self.unlist(slot);
        self.mark_stale(slot);
        if let Some(bounds) = self.bounds_of(slot) {
            bounds.set(UNSURE);
        }
    }

    pub fn unlist(&self, slot: u32) {
        if let Some(cell) = self.slots.get(slot as usize) {
            cell.set(Reach::Unknown);
            self.spots[slot as usize].set(None);
            self.stir();
            self.bulks[slot as usize].set(None);
        }
        self.forget_facts(slot);
    }

    pub fn forget_facts(&self, slot: u32) {
        if let Some(facts) = self.facts.get(slot as usize) {
            facts.set(None);
        }
    }

    pub fn join(&mut self, slot: u32, (group, fresh): (u32, bool)) {
        let Some(cell) = self.groups.get(slot as usize) else {
            return;
        };
        cell.set(group);
        self.positions[slot as usize].set(NO_POSITION);
        if self.bounds.len() <= group as usize {
            self.bounds.resize_with(group as usize + 1, || Cell::new(UNSURE));
        }
        if self.dirty.len() <= group as usize {
            self.dirty.resize_with(group as usize + 1, || Cell::new(FULL_REBUILD));
        }
        match self.slots[slot as usize].get() {
            reach @ (Reach::Area(_) | Reach::Gone) if !fresh => self.widen(slot, reach),
            _ => self.bounds[group as usize].set(UNSURE),
        }
    }

    fn widen(&self, slot: u32, reach: Reach) {
        let (Some(cell), Reach::Area(area)) = (self.bounds_of(slot), reach) else {
            return;
        };
        let bounds = cell.get();
        if !bounds.min[0].is_nan() {
            cell.set(union(&bounds, &area));
        }
    }

    pub(super) fn footprint(&self, slot: u32) -> Footprint {
        self.footprints.get(slot as usize).map_or(Footprint::NONE, Cell::get)
    }

    pub(super) fn set_footprint(&self, slot: u32, footprint: Footprint) {
        if let Some(cell) = self.footprints.get(slot as usize) {
            cell.set(footprint);
        }
    }

    pub(super) fn set_position(&self, slot: u32, position: usize) {
        if let Some(cell) = self.positions.get(slot as usize) {
            cell.set(if position < 64 { position as u16 } else { NO_POSITION });
        }
    }

    pub(super) fn take_dirty(&self, group: u32) -> u64 {
        self.dirty.get(group as usize).map_or(FULL_REBUILD, |flag| flag.replace(0))
    }

    fn mark_stale(&self, slot: u32) {
        if let Some(group) = self.groups.get(slot as usize).map(Cell::get)
            && let Some(flag) = self.dirty.get(group as usize)
        {
            let pos = self.positions[slot as usize].get();
            if pos < 64 {
                flag.set(flag.get() | (1u64 << pos));
            } else {
                flag.set(FULL_REBUILD);
            }
        }
    }

    fn bounds_of(&self, slot: u32) -> Option<&Cell<Aabb>> {
        self.groups.get(slot as usize).and_then(|group| self.bounds.get(group.get() as usize))
    }
}

impl Entities {
    pub(in crate::game) fn stirs(&self) -> u64 {
        self.reaches.stirs.get()
    }

    pub(in crate::game) fn push(&mut self, id: i32, impulse: [f64; 3]) {
        if let Some(entity) = self.members.get_mut(&id) {
            self.reaches.forget_facts(entity.slot);
            entity.push(impulse);
        }
    }

    pub(super) fn member_bulk(&self, id: i32) -> Option<(&Entity, Bulk)> {
        let entity = self.members.get(&id)?;
        let Some(cell) = self.reaches.bulks.get(entity.slot as usize) else {
            return Some((entity, Bulk::of(entity)));
        };
        if let Some((owner, bulk)) = cell.get()
            && owner == id
        {
            return Some((entity, bulk));
        }
        let bulk = Bulk::of(entity);
        cell.set(Some((id, bulk)));
        Some((entity, bulk))
    }

    pub(in crate::game) fn facts_in_slot(&self, id: i32, slot: u32) -> Option<Facts> {
        let cell = self.reaches.facts.get(slot as usize);
        if let Some((owner, facts)) = cell.and_then(Cell::get)
            && owner == id
        {
            return Some(facts);
        }
        let entity = self.members.get(&id)?;
        let facts = Facts::of(entity);
        if let Some(cell) = cell.filter(|_| entity.slot == slot) {
            cell.set(Some((id, facts)));
        }
        Some(facts)
    }

    pub(in crate::game) fn spot_in_slot(&self, id: i32, slot: u32) -> Option<Spot> {
        let cell = self.reaches.spots.get(slot as usize);
        if let Some((owner, spot)) = cell.and_then(Cell::get)
            && owner == id
        {
            return Some(spot);
        }
        let entity = self.members.get(&id)?;
        let spot = Spot::of(entity);
        if let Some(cell) = cell.filter(|_| entity.slot == slot) {
            cell.set(Some((id, spot)));
        }
        Some(spot)
    }

    pub(super) fn section_reaches(&self, group: u32, ids: &[i32], slots: &[u32], area: &Aabb) -> bool {
        let Some(cell) = self.reaches.bounds.get(group as usize) else {
            return true;
        };
        let mut bounds = cell.get();
        if bounds.min[0].is_nan() {
            bounds = EMPTY;
            for (&id, &slot) in ids.iter().zip(slots) {
                if let Some(reach) = self.reach_of(id, slot) {
                    bounds = union(&bounds, &reach);
                }
            }
            cell.set(bounds);
        }
        bounds.intersects(area)
    }

    pub(super) fn reach_of(&self, id: i32, slot: u32) -> Option<Aabb> {
        let cell = self.reaches.slots.get(slot as usize)?;
        let reach = match cell.get() {
            Reach::Unknown => {
                let entity = self.members.get(&id)?;
                let reach = if entity.removed { Reach::Gone } else { Reach::Area(entity.bounding_box()) };
                cell.set(reach);
                reach
            }
            known => known,
        };
        match reach {
            Reach::Area(bounds) => Some(bounds),
            _ => None,
        }
    }

    pub(super) fn reaches(&self, id: i32, slot: u32, area: &Aabb) -> bool {
        let Some(cell) = self.reaches.slots.get(slot as usize) else {
            return false;
        };
        let reach = match cell.get() {
            Reach::Unknown => {
                let Some(entity) = self.members.get(&id) else {
                    return false;
                };
                let reach = if entity.removed {
                    Reach::Gone
                } else {
                    Reach::Area(entity.bounding_box())
                };
                cell.set(reach);
                reach
            }
            known => known,
        };
        matches!(reach, Reach::Area(bounds) if bounds.intersects(area))
    }
}

fn union(first: &Aabb, second: &Aabb) -> Aabb {
    Aabb { min: [0, 1, 2].map(|axis| first.min[axis].min(second.min[axis])), max: [0, 1, 2].map(|axis| first.max[axis].max(second.max[axis])) }
}
