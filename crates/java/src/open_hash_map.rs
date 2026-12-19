use std::borrow::Borrow;
use std::mem;

use crate::hash::{block_pos_hash, string_hash, uuid_hash};

const INT_PHI: u32 = 0x9E37_79B9;
const LONG_PHI: u64 = 0x9E37_79B9_7F4A_7C15;
const DEFAULT_INITIAL_SIZE: usize = 16;
const DEFAULT_LOAD_FACTOR: f32 = 0.75;
const MIN_TABLE: usize = 2;
const SHRINK_DIVISOR: usize = 4;

pub trait JavaHash: Eq {
    fn java_hash(&self) -> i32;

    fn is_null_key(&self) -> bool {
        false
    }

    fn slot(&self) -> u32 {
        mix(self.java_hash())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongKey(pub i64);

impl JavaHash for LongKey {
    fn java_hash(&self) -> i32 {
        (self.0 ^ (self.0 as u64 >> 32) as i64) as i32
    }

    fn is_null_key(&self) -> bool {
        self.0 == 0
    }

    fn slot(&self) -> u32 {
        let h = (self.0 as u64).wrapping_mul(LONG_PHI);
        let h = h ^ (h >> 32);
        (h ^ (h >> 16)) as u32
    }
}

impl JavaHash for str {
    fn java_hash(&self) -> i32 {
        string_hash(self)
    }
}

impl JavaHash for String {
    fn java_hash(&self) -> i32 {
        string_hash(self)
    }
}

impl JavaHash for i32 {
    fn java_hash(&self) -> i32 {
        *self
    }

    fn is_null_key(&self) -> bool {
        *self == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockPosKey(pub [i32; 3]);

impl JavaHash for BlockPosKey {
    fn java_hash(&self) -> i32 {
        block_pos_hash(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UuidKey(pub u128);

impl JavaHash for UuidKey {
    fn java_hash(&self) -> i32 {
        uuid_hash(self.0)
    }
}

#[derive(Clone, Debug)]
pub struct OpenHashMap<K, V> {
    slots: Vec<Option<(K, V, u32)>>,
    size: usize,
    min_n: usize,
    max_fill: usize,
    load_factor: f32,
}

impl<K: JavaHash, V> Default for OpenHashMap<K, V> {
    fn default() -> Self {
        OpenHashMap::with_expected(DEFAULT_INITIAL_SIZE, DEFAULT_LOAD_FACTOR)
    }
}

impl<K: JavaHash, V> OpenHashMap<K, V> {
    pub fn with_expected(expected: usize, load_factor: f32) -> Self {
        let n = array_size(expected, load_factor);
        OpenHashMap {
            slots: Vec::new(),
            size: 0,
            min_n: n,
            max_fill: max_fill(n, load_factor),
            load_factor,
        }
    }

    pub fn len(&self) -> usize {
        self.size
    }

    pub fn try_capacity(&mut self, capacity: usize) {
        self.table();
        let needed = ((capacity as f32 / self.load_factor).ceil() as usize).next_power_of_two().max(MIN_TABLE);
        if needed > self.n() {
            self.rehash(needed, usize::MAX);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub fn get<Q: JavaHash + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let pos = self.find(key).ok()?;
        self.slots[pos].as_ref().map(|(_, value, _)| value)
    }

    pub fn get_hashed(&self, key: &str, hash: i32) -> Option<&V>
    where
        K: Borrow<str>,
    {
        let pos = self.find_in_slot(key, mix(hash)).ok()?;
        self.slots[pos].as_ref().map(|(_, value, _)| value)
    }

    pub fn position_hashed(&self, key: &str, hash: i32) -> Option<usize>
    where
        K: Borrow<str>,
    {
        self.find_in_slot(key, mix(hash)).ok()
    }

    pub fn value_at(&self, position: usize) -> Option<&V> {
        self.slots.get(position)?.as_ref().map(|(_, value, _)| value)
    }

    pub fn get_mut_hashed(&mut self, key: &str, hash: i32) -> Option<&mut V>
    where
        K: Borrow<str>,
    {
        let pos = self.find_in_slot(key, mix(hash)).ok()?;
        self.slots[pos].as_mut().map(|(_, value, _)| value)
    }

    pub fn get_or_insert_hashed(&mut self, key: &str, hash: i32, create: impl FnOnce() -> (K, V)) -> &mut V
    where
        K: Borrow<str>,
    {
        self.table();
        let pos = match self.find_in_slot(key, mix(hash)) {
            Ok(pos) => pos,
            Err(pos) => {
                let (key, value) = create();
                self.slots[pos] = Some((key, value, mix(hash)));
                self.grow(pos)
            }
        };
        self.slots[pos].as_mut().map(|(_, value, _)| value).expect("the slot was just filled")
    }

    pub fn get_mut<Q: JavaHash + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        let pos = self.find(key).ok()?;
        self.slots[pos].as_mut().map(|(_, value, _)| value)
    }

    pub fn get_slot<Q: JavaHash + ?Sized>(&self, key: &Q) -> Option<(usize, &V)>
    where
        K: Borrow<Q>,
    {
        let pos = self.find(key).ok()?;
        self.slots[pos].as_ref().map(|(_, value, _)| (pos, value))
    }

    pub fn contains_key<Q: JavaHash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.find(key).is_ok()
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.table();
        match self.find(&key) {
            Ok(pos) => self.slots[pos].as_mut().map(|(_, old, _)| mem::replace(old, value)),
            Err(pos) => {
                let slot = key.slot();
                self.slots[pos] = Some((key, value, slot));
                self.grow(pos);
                None
            }
        }
    }

    pub fn get_or_insert_with(&mut self, key: K, create: impl FnOnce() -> V) -> &mut V {
        self.table();
        let pos = match self.find(&key) {
            Ok(pos) => pos,
            Err(pos) => {
                let slot = key.slot();
                self.slots[pos] = Some((key, create(), slot));
                self.grow(pos)
            }
        };
        self.slots[pos].as_mut().map(|(_, value, _)| value).expect("the slot was just filled")
    }

    pub fn get_or_insert_by<Q: JavaHash + ?Sized>(&mut self, key: &Q, create: impl FnOnce() -> (K, V)) -> &mut V
    where
        K: Borrow<Q>,
    {
        self.table();
        let pos = match self.find(key) {
            Ok(pos) => pos,
            Err(pos) => {
                let (found, value) = create();
                self.slots[pos] = Some((found, value, key.slot()));
                self.grow(pos)
            }
        };
        self.slots[pos].as_mut().map(|(_, value, _)| value).expect("the slot was just filled")
    }

    pub fn remove<Q: JavaHash + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let pos = self.find(key).ok()?;
        let (_, value, _) = self.slots[pos].take()?;
        self.size -= 1;
        if pos != self.n() {
            self.shift_keys(pos, |_| {});
        }
        self.shrink(pos);
        Some(value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.slots.iter().rev().flatten().map(|(key, value, _)| (key, value))
    }

    pub fn stream(&self) -> impl Iterator<Item = (&K, &V)> {
        let (table, null) = self.slots.split_at(self.slots.len().saturating_sub(1));
        null.iter().chain(table).flatten().map(|(key, value, _)| (key, value))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.slots.iter_mut().rev().flatten().map(|(key, value, _)| (&*key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, value)| value)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.iter_mut().map(|(_, value)| value)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool)
    where
        K: Clone,
    {
        if self.slots.is_empty() {
            return;
        }
        let n = self.n();
        let mut null_pending = self.slots[n].is_some();
        let mut pos = n as isize;
        let mut wrapped: Vec<K> = Vec::new();
        for _ in 0..self.size {
            let index = if std::mem::take(&mut null_pending) {
                n
            } else {
                loop {
                    pos -= 1;
                    if pos < 0 {
                        let key = &wrapped[(-pos - 1) as usize];
                        break self.find(key).expect("a wrapped key is still in the map");
                    }
                    if self.slots[pos as usize].is_some() {
                        break pos as usize;
                    }
                }
            };
            let Some((key, value, _)) = self.slots[index].as_mut() else { continue };
            if keep(key, value) {
                continue;
            }
            if pos < 0 {
                let key = key.clone();
                self.remove(&key);
                continue;
            }
            self.slots[index] = None;
            self.size -= 1;
            if index != n {
                self.shift_keys(index, |key| wrapped.push(key.clone()));
            }
        }
    }

    fn table(&mut self) {
        if self.slots.is_empty() {
            self.slots = empty(self.min_n);
        }
    }

    fn n(&self) -> usize {
        self.slots.len() - 1
    }

    fn mask(&self) -> usize {
        self.n() - 1
    }

    fn shrink(&mut self, tracked: usize) {
        let n = self.n();
        if n > self.min_n && self.size < self.max_fill / SHRINK_DIVISOR && n > DEFAULT_INITIAL_SIZE {
            self.rehash(n / 2, tracked);
        }
    }

    fn find<Q: JavaHash + ?Sized>(&self, key: &Q) -> Result<usize, usize>
    where
        K: Borrow<Q>,
    {
        if self.slots.is_empty() {
            return Err(0);
        }
        if key.is_null_key() {
            let n = self.n();
            return if self.slots[n].is_some() { Ok(n) } else { Err(n) };
        }
        self.find_in_slot(key, key.slot())
    }

    fn find_in_slot<Q: PartialEq + ?Sized>(&self, key: &Q, slot: u32) -> Result<usize, usize>
    where
        K: Borrow<Q>,
    {
        if self.slots.is_empty() {
            return Err(0);
        }
        let mask = self.mask();
        let mut pos = slot as usize & mask;
        loop {
            match &self.slots[pos] {
                None => return Err(pos),
                Some((found, _, stored)) if *stored == slot && found.borrow() == key => return Ok(pos),
                Some(_) => pos = (pos + 1) & mask,
            }
        }
    }

    fn grow(&mut self, pos: usize) -> usize {
        let before = self.size;
        self.size += 1;
        if before >= self.max_fill {
            return self.rehash(array_size(self.size + 1, self.load_factor), pos);
        }
        pos
    }

    fn shift_keys(&mut self, mut pos: usize, mut wrapped: impl FnMut(&K)) {
        let mask = self.mask();
        loop {
            let last = pos;
            pos = (last + 1) & mask;
            loop {
                let Some((_, _, stored)) = &self.slots[pos] else {
                    self.slots[last] = None;
                    return;
                };
                let slot = *stored as usize & mask;
                let stays = if last <= pos {
                    last >= slot || slot > pos
                } else {
                    last >= slot && slot > pos
                };
                if stays {
                    break;
                }
                pos = (pos + 1) & mask;
            }
            if pos < last
                && let Some((key, _, _)) = &self.slots[pos]
            {
                wrapped(key);
            }
            self.slots[last] = self.slots[pos].take();
        }
    }

    fn rehash(&mut self, new_n: usize, tracked: usize) -> usize {
        let mut old = mem::replace(&mut self.slots, empty(new_n));
        let old_n = old.len() - 1;
        self.slots[new_n] = old[old_n].take();
        let mask = new_n - 1;
        let mut moved = if tracked == old_n { new_n } else { tracked };
        for (index, entry) in old.into_iter().enumerate().rev() {
            let Some(entry) = entry else {
                continue;
            };
            let mut pos = entry.2 as usize & mask;
            while self.slots[pos].is_some() {
                pos = (pos + 1) & mask;
            }
            self.slots[pos] = Some(entry);
            if index == tracked {
                moved = pos;
            }
        }
        self.max_fill = max_fill(new_n, self.load_factor);
        moved
    }
}

fn mix(hash: i32) -> u32 {
    let h = (hash as u32).wrapping_mul(INT_PHI);
    h ^ (h >> 16)
}

fn array_size(expected: usize, load_factor: f32) -> usize {
    let needed = (expected as f64 / f64::from(load_factor)).ceil() as usize;
    needed.next_power_of_two().max(MIN_TABLE)
}

fn max_fill(n: usize, load_factor: f32) -> usize {
    ((n as f64 * f64::from(load_factor)).ceil() as usize).min(n - 1)
}

fn empty<K, V>(n: usize) -> Vec<Option<(K, V, u32)>> {
    (0..=n).map(|_| None).collect()
}
