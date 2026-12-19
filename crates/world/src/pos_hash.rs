use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Default)]
pub struct PosHasher(u64);

impl Hasher for PosHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(MULTIPLIER);
        }
    }

    fn write_i32(&mut self, value: i32) {
        let mixed = (u64::from(value as u32) ^ self.0).wrapping_mul(MULTIPLIER);
        self.0 = mixed ^ mixed >> 32;
    }

    fn write_u32(&mut self, value: u32) {
        let mixed = (u64::from(value) ^ self.0).wrapping_mul(MULTIPLIER);
        self.0 = mixed ^ mixed >> 32;
    }

    fn write_i64(&mut self, value: i64) {
        let mixed = ((value as u64) ^ self.0).wrapping_mul(MULTIPLIER);
        self.0 = mixed ^ mixed >> 32;
    }
}

pub type PosMap<K, V> = HashMap<K, V, BuildHasherDefault<PosHasher>>;
pub type PosSet<K> = HashSet<K, BuildHasherDefault<PosHasher>>;
