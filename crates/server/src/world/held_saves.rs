use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::chunk_io::SaveJob;
use super::pos_hash::PosMap;

const HOLD: Duration = Duration::from_secs(25);

type Place = (usize, (i32, i32));

#[derive(Default)]
pub struct HeldSaves {
    jobs: PosMap<(i32, i32, i32), (Instant, SaveJob)>,
    due: VecDeque<(Instant, Place)>,
}

fn key((level, (x, z)): Place) -> (i32, i32, i32) {
    (level as i32, x, z)
}

impl HeldSaves {
    pub fn hold(&mut self, job: SaveJob) {
        let place = (job.level, job.pos);
        if let Some((_, held)) = self.jobs.get_mut(&key(place)) {
            *held = job;
            return;
        }
        let due = Instant::now() + HOLD;
        self.jobs.insert(key(place), (due, job));
        self.due.push_back((due, place));
    }

    pub fn next_due(&mut self) -> Option<Instant> {
        while let Some((due, place)) = self.due.front() {
            if self.jobs.get(&key(*place)).is_some_and(|(held_until, _)| held_until == due) {
                return Some(*due);
            }
            self.due.pop_front();
        }
        None
    }

    pub fn take_due(&mut self) -> Option<SaveJob> {
        if self.next_due()? > Instant::now() {
            return None;
        }
        let (_, place) = self.due.pop_front()?;
        self.take(place)
    }

    pub fn take(&mut self, place: Place) -> Option<SaveJob> {
        self.jobs.remove(&key(place)).map(|(_, job)| job)
    }

    pub fn take_all(&mut self) -> Vec<SaveJob> {
        let due = std::mem::take(&mut self.due);
        due.into_iter().filter_map(|(_, place)| self.take(place)).collect()
    }
}
