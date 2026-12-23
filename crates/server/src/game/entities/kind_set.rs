use std::cell::RefCell;
use std::ops::BitAnd;

use calcite_data::entity_types;

use crate::world::pos_hash::PosMap;

const WORD_BITS: usize = u64::BITS as usize;
const WORDS: usize = 4;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct KindSet([u64; WORDS]);

impl KindSet {
    pub fn of(wanted: impl Fn(usize) -> bool) -> KindSet {
        let mut set = KindSet::default();
        for kind in (0..entity_types().len()).filter(|&kind| wanted(kind)) {
            set.insert(kind);
        }
        set
    }

    pub fn one(kind: usize) -> KindSet {
        let mut set = KindSet::default();
        set.insert(kind);
        set
    }

    pub fn named(names: &'static [&'static str]) -> KindSet {
        thread_local!(static KNOWN: RefCell<PosMap<(usize, usize), KindSet>> = RefCell::default());
        let key = (names.as_ptr() as usize, names.len());
        KNOWN.with_borrow_mut(|known| *known.entry(key).or_insert_with(|| KindSet::of(|kind| names.contains(&entity_types()[kind].name))))
    }

    pub fn of_class(class: &'static str) -> KindSet {
        thread_local!(static KNOWN: RefCell<PosMap<(usize, usize), KindSet>> = RefCell::default());
        let key = (class.as_ptr() as usize, class.len());
        KNOWN.with_borrow_mut(|known| *known.entry(key).or_insert_with(|| KindSet::of(|kind| calcite_data::entity_is(kind, class))))
    }

    pub fn insert(&mut self, kind: usize) {
        self.0[kind / WORD_BITS] |= 1 << (kind % WORD_BITS);
    }

    pub fn remove(&mut self, kind: usize) {
        self.0[kind / WORD_BITS] &= !(1 << (kind % WORD_BITS));
    }

    pub fn contains(&self, kind: usize) -> bool {
        self.0.get(kind / WORD_BITS).is_some_and(|word| word >> (kind % WORD_BITS) & 1 != 0)
    }

    pub fn without(mut self, kind: usize) -> KindSet {
        self.remove(kind);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0 == [0; WORDS]
    }

    pub fn iter(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(at, word)| {
            std::iter::successors((word != 0).then_some(word), |word| Some(word & (word - 1)).filter(|&word| word != 0)).map(move |word| at * WORD_BITS + word.trailing_zeros() as usize)
        })
    }
}

impl BitAnd for KindSet {
    type Output = KindSet;

    fn bitand(self, other: KindSet) -> KindSet {
        KindSet(std::array::from_fn(|at| self.0[at] & other.0[at]))
    }
}

#[cfg(test)]
mod tests {
    use super::{KindSet, WORD_BITS, WORDS};

    #[test]
    fn every_entity_kind_fits() {
        assert!(calcite_data::entity_types().len() <= WORDS * WORD_BITS);
        let every = KindSet::of(|_| true);
        assert_eq!(every.iter().collect::<Vec<_>>(), (0..calcite_data::entity_types().len()).collect::<Vec<_>>());
    }

    #[test]
    fn sets_follow_names_and_classes() {
        static NAMES: &[&str] = &["minecraft:wolf", "minecraft:zombie"];
        let named = KindSet::named(NAMES);
        for (kind, entity) in calcite_data::entity_types().iter().enumerate() {
            assert_eq!(named.contains(kind), NAMES.contains(&entity.name));
            assert_eq!(KindSet::of_class("Monster").contains(kind), calcite_data::entity_is(kind, "Monster"));
        }
        assert!((named & KindSet::default()).is_empty());
    }
}
