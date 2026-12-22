use crate::path_type::PathType;
use crate::pos::{as_long, mix};
use crate::tuning::tuning;

const EMPTY: u64 = 0;

#[derive(Clone, PartialEq, Eq)]
pub struct PathTypeCache {
    slots: Vec<u64>,
    mask: u64,
}

impl Default for PathTypeCache {
    fn default() -> PathTypeCache {
        let size = tuning().cache.size;
        PathTypeCache {
            slots: vec![EMPTY; size],
            mask: size as u64 - 1,
        }
    }
}

impl PathTypeCache {
    pub fn get_or_compute(&mut self, x: i32, y: i32, z: i32, compute: impl FnOnce() -> PathType) -> PathType {
        let mixed = mix(as_long(x, y, z)) as u64;
        let index = (mixed & self.mask) as usize;
        let slot = self.slots[index];
        if self.holds(slot, mixed) {
            PathType::from_id((slot & self.mask) as u8 - 1).expect("the cache stores path types")
        } else {
            let computed = compute();
            self.store(index, mixed, computed.id());
            computed
        }
    }

    fn holds(&self, slot: u64, mixed: u64) -> bool {
        slot & !self.mask == mixed & !self.mask && slot & self.mask != EMPTY
    }

    fn store(&mut self, index: usize, mixed: u64, id: u8) {
        self.slots[index] = mixed & !self.mask | (u64::from(id) + 1);
    }

    pub fn invalidate(&mut self, x: i32, y: i32, z: i32) {
        let mixed = mix(as_long(x, y, z)) as u64;
        let index = (mixed & self.mask) as usize;
        if self.slots[index] & !self.mask == mixed & !self.mask {
            self.slots[index] &= !self.mask;
        }
    }
}
