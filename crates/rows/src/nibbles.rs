use triomphe::ThinArc;

use crate::fold::{Folding, folded_word, index_words};

pub const NIBBLE_BYTES: usize = 2048;
const WORDS: usize = NIBBLE_BYTES / 8;
const INDEX_WORDS: usize = index_words(WORDS);

#[derive(Clone, Debug)]
pub struct Nibbles(ThinArc<(), u64>);

impl Nibbles {
    pub fn new(bytes: &[u8; NIBBLE_BYTES]) -> Nibbles {
        let mut words = [0; WORDS];
        for (word, bytes) in words.iter_mut().zip(bytes.as_chunks().0) {
            *word = u64::from_le_bytes(*bytes);
        }
        let mut folding = Folding::new();
        let stored = folding.fold(&words).unwrap_or(&words);
        Nibbles(ThinArc::from_header_and_slice((), stored))
    }

    #[inline(always)]
    fn word(&self, at: usize) -> u64 {
        let stored = &self.0.slice;
        if stored.len() == WORDS { stored[at] } else { folded_word(stored, INDEX_WORDS, at) }
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> u8 {
        (self.word(index >> 4) >> ((index & 15) << 2) & 15) as u8
    }

    pub fn to_bytes(&self) -> [u8; NIBBLE_BYTES] {
        let mut bytes = [0; NIBBLE_BYTES];
        for (at, bytes) in bytes.as_chunks_mut().0.iter_mut().enumerate() {
            *bytes = self.word(at).to_le_bytes();
        }
        bytes
    }

    pub fn uniform(&self) -> Option<u8> {
        let stored = &self.0.slice;
        if stored.len() != INDEX_WORDS + 1 {
            return None;
        }
        let first = stored[INDEX_WORDS];
        let value = first & 15;
        (first == value * (u64::MAX / 15)).then_some(value as u8)
    }

    pub fn is_same(&self, other: &Nibbles) -> bool {
        self.0.as_ptr() == other.0.as_ptr()
    }
}

impl PartialEq for Nibbles {
    fn eq(&self, other: &Nibbles) -> bool {
        self.is_same(other) || (0..WORDS).all(|at| self.word(at) == other.word(at))
    }
}

impl Eq for Nibbles {}

#[cfg(test)]
mod tests {
    use super::{INDEX_WORDS, NIBBLE_BYTES, Nibbles, WORDS};

    #[test]
    fn nibbles_read_back_as_stored() {
        let mut state = 1u32;
        let mut next = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            state >> 16
        };
        for kinds in [1, 2, 9, 60, 255, 256, 60_000] {
            let mut bytes = [0u8; NIBBLE_BYTES];
            for row in bytes.as_chunks_mut::<8>().0 {
                *row = (u64::from(next() % kinds) * 0x0102_0408_1020_4081).to_le_bytes();
            }
            let nibbles = Nibbles::new(&bytes);
            assert_eq!(nibbles.0.slice.len() < WORDS, kinds < 1000);
            assert_eq!(nibbles.to_bytes(), bytes);
            for index in 0..NIBBLE_BYTES * 2 {
                assert_eq!(nibbles.get(index), bytes[index / 2] >> (index % 2 * 4) & 15);
            }
        }
        for value in 0..16 {
            let nibbles = Nibbles::new(&[value * 17; NIBBLE_BYTES]);
            assert_eq!((nibbles.uniform(), nibbles.0.slice.len()), (Some(value), INDEX_WORDS + 1));
        }
    }
}
