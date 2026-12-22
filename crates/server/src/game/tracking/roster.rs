use calcite_java::OpenHashMap;
use calcite_world::pos_hash::PosSet;

use super::{Owner, Sight, Tracked};
use crate::game::entities::{Entities, NO_SLOT};

struct Row {
    id: i32,
    slot: u32,
}

impl Row {
    fn may_be_near(&self, sight: &Sight, entities: &Entities) -> bool {
        self.slot == NO_SLOT || entities.spot_in_slot(self.id, self.slot).is_some_and(|spot| spot.carrying || sight.in_view(spot.position))
    }
}

#[derive(Default)]
pub struct Roster {
    rows: Vec<Row>,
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
        self.rows.extend(tracked.iter().map(|(&id, tracked)| Row { id, slot: if tracked.owner == Owner::Entity { tracked.slot } else { NO_SLOT } }));
        self.current = true;
    }

    pub fn concerned(&mut self, tracked: &OpenHashMap<i32, Tracked>, sight: &Sight, entities: &Entities, seen: &PosSet<i32>) -> &[i32] {
        self.refresh(tracked);
        let Roster { rows, concerned, .. } = self;
        concerned.clear();
        concerned.extend(rows.iter().filter(|row| row.may_be_near(sight, entities)).map(|row| row.id));
        if concerned.iter().filter(|id| seen.contains(id)).count() < seen.len() {
            concerned.clear();
            concerned.extend(rows.iter().filter(|row| row.may_be_near(sight, entities) || seen.contains(&row.id)).map(|row| row.id));
        }
        concerned
    }
}
