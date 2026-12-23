use std::ops::RangeInclusive;

use super::kind_set::KindSet;

const TRACKED: usize = 64;

#[derive(Default)]
struct Home {
    count: usize,
    keys: Vec<i64>,
}

#[derive(Default)]
pub struct Homes {
    present: KindSet,
    kinds: Vec<Home>,
}

impl Homes {
    pub fn settle(&mut self, kind: usize, key: i64) {
        if self.kinds.len() <= kind {
            self.kinds.resize_with(kind + 1, Home::default);
        }
        let home = &mut self.kinds[kind];
        if home.keys.len() == home.count {
            if home.count < TRACKED {
                home.keys.push(key);
            } else {
                home.keys = Vec::new();
            }
        }
        home.count += 1;
        self.present.insert(kind);
    }

    pub fn leave(&mut self, kind: usize, key: i64) {
        let Some(home) = self.kinds.get_mut(kind) else {
            return;
        };
        if home.keys.len() == home.count
            && let Some(at) = home.keys.iter().position(|&known| known == key)
        {
            home.keys.swap_remove(at);
        }
        home.count -= 1;
        if home.count == 0 {
            self.present.remove(kind);
        }
    }

    pub fn may_hold(&self, wanted: &KindSet, unpack: impl Fn(i64) -> [i64; 3], ranges: &[RangeInclusive<i64>; 3]) -> bool {
        (*wanted & self.present).iter().any(|kind| {
            let home = &self.kinds[kind];
            home.keys.len() != home.count || home.keys.iter().any(|&key| unpack(key).iter().zip(ranges).all(|(axis, range)| range.contains(axis)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Homes, TRACKED};
    use crate::game::entities::kind_set::KindSet;

    #[test]
    fn a_kind_is_found_only_near_its_homes() {
        let mut homes = Homes::default();
        let unpack = |key: i64| [key, 0, 0];
        let near = |homes: &Homes, kind: usize, at: i64| homes.may_hold(&KindSet::one(kind), unpack, &[at - 1..=at + 1, 0..=0, 0..=0]);
        homes.settle(3, 10);
        homes.settle(3, 10);
        assert!(near(&homes, 3, 9) && !near(&homes, 3, 8) && !near(&homes, 4, 10));
        homes.leave(3, 10);
        assert!(near(&homes, 3, 10));
        homes.leave(3, 10);
        assert!(!near(&homes, 3, 10));
        for key in 0..=TRACKED as i64 {
            homes.settle(5, key);
        }
        assert!(near(&homes, 5, -500));
        for key in 0..=TRACKED as i64 {
            homes.leave(5, key);
        }
        assert!(!near(&homes, 5, 0));
        homes.settle(5, 7);
        assert!(near(&homes, 5, 7) && !near(&homes, 5, 20));
    }
}
