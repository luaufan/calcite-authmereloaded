const START_CAPACITY: usize = 256;
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

pub trait TableKey: Copy + Eq {
    fn spread(self) -> u64;
}

impl TableKey for i32 {
    fn spread(self) -> u64 {
        u64::from(self as u32).wrapping_mul(GOLDEN)
    }
}

impl TableKey for i64 {
    fn spread(self) -> u64 {
        let mixed = (self as u64).wrapping_mul(GOLDEN);
        mixed ^ (mixed >> 29)
    }
}

impl TableKey for [u64; 6] {
    fn spread(self) -> u64 {
        self.iter().fold(0u64, |hash, &part| (hash ^ part).wrapping_mul(GOLDEN).rotate_left(23))
    }
}

pub struct FlatTable<K, V> {
    slots: Vec<Option<(K, V)>>,
    used: Vec<usize>,
    shift: u32,
}

impl<K: TableKey, V: Copy> Default for FlatTable<K, V> {
    fn default() -> FlatTable<K, V> {
        FlatTable { slots: Vec::new(), used: Vec::new(), shift: 0 }
    }
}

impl<K: TableKey, V: Copy> FlatTable<K, V> {
    pub fn get(&self, key: K) -> Option<V> {
        if self.slots.is_empty() {
            return None;
        }
        let mask = self.slots.len() - 1;
        let mut index = (key.spread() >> self.shift) as usize;
        loop {
            match self.slots[index] {
                Some((stored, value)) if stored == key => return Some(value),
                Some(_) => index = (index + 1) & mask,
                None => return None,
            }
        }
    }

    pub fn insert(&mut self, key: K, value: V) {
        if (self.used.len() + 1) * 2 > self.slots.len() {
            self.grow();
        }
        let mask = self.slots.len() - 1;
        let mut index = (key.spread() >> self.shift) as usize;
        loop {
            match self.slots[index] {
                Some((stored, _)) if stored == key => {
                    self.slots[index] = Some((key, value));
                    return;
                }
                Some(_) => index = (index + 1) & mask,
                None => {
                    self.slots[index] = Some((key, value));
                    self.used.push(index);
                    return;
                }
            }
        }
    }

    pub fn clear(&mut self) {
        for &index in &self.used {
            self.slots[index] = None;
        }
        self.used.clear();
    }

    fn grow(&mut self) {
        let entries: Vec<(K, V)> = self.used.iter().filter_map(|&index| self.slots[index]).collect();
        let capacity = (self.slots.len() * 2).max(START_CAPACITY);
        self.slots = vec![None; capacity];
        self.shift = 64 - capacity.trailing_zeros();
        self.used.clear();
        for (key, value) in entries {
            self.insert(key, value);
        }
    }
}
