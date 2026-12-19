use crate::embedded::{LoadingView, Stage};

use super::World;

const UNLOADED: char = '.';
const FIRST_STATUS: u8 = b'a';

impl World {
    pub fn report_load_start(&self, stage: Stage, total: i32) {
        if let Some(view) = &self.loading {
            view.start(stage, total);
        }
    }

    pub fn report_load_update(&mut self, stage: Stage, ready: i32, total: i32) {
        if self.loading.as_ref().is_some_and(LoadingView::is_due) {
            if let Some(view) = &self.loading {
                view.update(stage, ready, total);
            }
            self.report_chunk_statuses();
        }
    }

    pub fn report_load_finish(&mut self, stage: Stage) {
        self.report_chunk_statuses();
        if let Some(view) = &self.loading {
            view.finish(stage);
        }
    }

    pub fn report_load_focus(&mut self, level: usize, chunk: (i32, i32)) {
        let dimension = self.levels[level].name.clone();
        if let Some(view) = &mut self.loading {
            view.move_to(level, &dimension, chunk);
        }
    }

    fn report_chunk_statuses(&mut self) {
        let Some((level, (left, top), diameter)) = self.loading.as_mut().and_then(LoadingView::take_area) else {
            return;
        };
        let chunk_map = &self.levels[level].chunk_map;
        let mut statuses = String::with_capacity((diameter * diameter) as usize);
        for x in 0..diameter {
            for z in 0..diameter {
                let status = chunk_map.latest_status((left + x, top + z));
                statuses.push(status.map_or(UNLOADED, |status| char::from(FIRST_STATUS + status.index() as u8)));
            }
        }
        if let Some(view) = &self.loading {
            view.send_statuses(&statuses);
        }
    }
}
