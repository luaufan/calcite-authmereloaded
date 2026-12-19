const ENTRIES: usize = 1024;
const MISSING: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Entry {
    section: i64,
    slot: u32,
    generation: u32,
}

const EMPTY: Entry = Entry { section: 0, slot: MISSING, generation: 0 };

pub(crate) struct SlotCache {
    entries: Box<[Entry; ENTRIES]>,
    generation: u32,
}

impl SlotCache {
    pub(crate) fn new() -> SlotCache {
        SlotCache { entries: Box::new([EMPTY; ENTRIES]), generation: 1 }
    }

    #[inline(always)]
    fn position(section: i64) -> usize {
        ((section >> 42 & 7) << 7 | (section >> 20 & 7) << 4 | section & 15) as usize
    }

    #[inline(always)]
    pub(crate) fn get(&self, section: i64) -> Option<Option<u32>> {
        let entry = &self.entries[Self::position(section)];
        (entry.generation == self.generation && entry.section == section).then_some((entry.slot != MISSING).then_some(entry.slot))
    }

    #[inline(always)]
    pub(crate) fn put(&mut self, section: i64, slot: Option<u32>) {
        self.entries[Self::position(section)] =
            Entry { section, slot: slot.unwrap_or(MISSING), generation: self.generation };
    }

    pub(crate) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.entries.fill(EMPTY);
            self.generation = 1;
        }
    }
}
