use calcite_java::OpenHashMap;
use calcite_world::pos_hash::PosSet;

use super::{Owner, Sight, Tracked};
use crate::game::entities::{Entities, NO_SLOT};

pub struct Row {
    pub id: i32,
    pub slot: u32,
    pub owner: Owner,
    pub section: [i32; 3],
    range: i32,
}

const ANYWHERE: [f64; 2] = [f64::NAN; 2];
const NOWHERE: [f64; 2] = [f64::INFINITY; 2];
const BATCH: usize = 8;

impl Row {
    fn place(&self, entities: &Entities) -> [f64; 2] {
        if self.slot == NO_SLOT {
            return ANYWHERE;
        }
        match entities.spot_in_slot(self.id, self.slot) {
            Some(spot) if spot.carrying => ANYWHERE,
            Some(spot) => [spot.position[0], spot.position[2]],
            None => NOWHERE,
        }
    }
}

#[derive(Default)]
pub struct Roster {
    rows: Vec<Row>,
    places: Vec<[f64; 2]>,
    placed: Option<u64>,
    current: bool,
    concerned: Vec<i32>,
}

impl Roster {
    pub fn outdate(&mut self) {
        self.current = false;
    }

    fn refresh(&mut self, tracked: &OpenHashMap<i32, Tracked>) {
        if self.current {
            return;
        }
        self.rows.clear();
        self.rows.extend(tracked.iter().map(|(&id, tracked)| Row { id, slot: if tracked.owner == Owner::Entity { tracked.slot } else { NO_SLOT }, owner: tracked.owner, section: tracked.last_section, range: tracked.range }));
        self.current = true;
        self.placed = None;
    }

    pub fn lend(&mut self, tracked: &OpenHashMap<i32, Tracked>) -> Vec<Row> {
        self.refresh(tracked);
        std::mem::take(&mut self.rows)
    }

    pub fn give_back(&mut self, rows: Vec<Row>) {
        self.rows = rows;
    }

    pub fn concerned(&mut self, tracked: &OpenHashMap<i32, Tracked>, sight: &Sight, entities: &Entities, seen: &PosSet<i32>) -> &[i32] {
        self.refresh(tracked);
        let Roster { rows, places, placed, concerned, .. } = self;
        if *placed != Some(entities.stirs()) {
            places.clear();
            places.extend(rows.iter().map(|row| row.place(entities)));
            *placed = Some(entities.stirs());
        }
        let mut met = 0;
        let changes = |row: &Row, place: [f64; 2], seen: bool| place[0].is_nan() || sight.shows(row.range, place) != seen;
        concerned.clear();
        for (rows, places) in rows.chunks(BATCH).zip(places.chunks(BATCH)) {
            let mut near = places.iter().enumerate().fold(0u32, |near, (at, &place)| near | u32::from(!sight.is_beyond_view(place)) << at);
            while near != 0 {
                let at = near.trailing_zeros() as usize;
                near &= near - 1;
                let (row, place) = (&rows[at], places[at]);
                let seen = seen.contains(&row.id);
                met += usize::from(seen);
                if changes(row, place, seen) {
                    concerned.push(row.id);
                }
            }
        }
        if met < seen.len() {
            concerned.clear();
            for (row, &place) in rows.iter().zip(&*places) {
                let seen = seen.contains(&row.id);
                if (seen || !sight.is_beyond_view(place)) && changes(row, place, seen) {
                    concerned.push(row.id);
                }
            }
        }
        concerned
    }
}
