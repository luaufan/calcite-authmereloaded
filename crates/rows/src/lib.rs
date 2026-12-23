mod fold;
mod nibbles;

pub use fold::{Folding, MAX_WORDS, folded_word, index_words};
pub use nibbles::{NIBBLE_BYTES, Nibbles};
pub use triomphe::{Arc as SoleArc, ThinArc};
