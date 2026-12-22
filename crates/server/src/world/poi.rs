use std::cell::{Cell, RefCell};

use calcite_data::{BlockState, poi_type_of_state};
use calcite_world::{Chunk, Palette};

use super::Level;
use crate::world::blocks::Pos;

const SECTION_BLOCKS: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub enum PoiEvent {
    Added(Pos),
    Updated(Pos),
    Removed(Pos),
}

#[derive(Default)]
pub struct PoiWatch {
    watched: Cell<bool>,
    events: RefCell<Vec<PoiEvent>>,
}

fn may_have_poi(palette: &Palette) -> bool {
    match palette {
        Palette::Single(state) => poi_type_of_state(*state).is_some(),
        Palette::Indirect(states) => states.iter().any(|state| poi_type_of_state(*state).is_some()),
        Palette::Global => true,
    }
}

impl PoiWatch {
    fn note(&self, event: PoiEvent) {
        if self.watched.get() {
            self.events.borrow_mut().push(event);
        }
    }
}

impl Level {
    pub(in crate::world) fn update_poi(&mut self, pos: Pos, old: BlockState, new: BlockState) {
        let (old, new) = (poi_type_of_state(u32::from(old.id())), poi_type_of_state(u32::from(new.id())));
        if old == new {
            return;
        }
        let poi = self.poi.get_mut();
        if old.is_some() {
            poi.remove(pos);
            self.poi_watch.note(PoiEvent::Removed(pos));
        }
        if let Some(kind) = new
            && poi.add(pos, kind)
        {
            self.poi_watch.note(PoiEvent::Added(pos));
        }
    }

    pub fn note_poi_update(&self, pos: Pos) {
        self.poi_watch.note(PoiEvent::Updated(pos));
    }

    pub fn watch_pois(&self, watched: bool) {
        self.poi_watch.watched.set(watched);
        if !watched {
            self.poi_watch.events.borrow_mut().clear();
        }
    }

    pub fn take_poi_events(&self) -> Vec<PoiEvent> {
        std::mem::take(&mut *self.poi_watch.events.borrow_mut())
    }

    pub(in crate::world) fn prefetch_poi(&mut self, (x, z): (i32, i32)) {
        self.poi.get_mut().prefetch(x, z);
    }

    pub(in crate::world) fn check_poi_consistency(&mut self, (x, z): (i32, i32), chunk: &Chunk) {
        let poi = self.poi.get_mut();
        let min_section = chunk.min_y >> 4;
        for (index, section) in chunk.sections.iter().enumerate() {
            let states = || (0..SECTION_BLOCKS).map(|block| section.blocks.get(block)).collect();
            poi.check_consistency((x, min_section + index as i32, z), states, may_have_poi(&section.blocks.palette));
        }
    }
}
