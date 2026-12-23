pub const MAX_WORDS: usize = 512;
const MAX_DISTINCT: usize = 256;
const PER_INDEX_WORD: usize = 8;
const SLOTS: usize = 1024;
const MIXER: u64 = 0x9E37_79B9_7F4A_7C15;

pub const fn index_words(words: usize) -> usize {
    words.div_ceil(PER_INDEX_WORD)
}

#[inline(always)]
pub fn folded_word(folded: &[u64], index_words: usize, at: usize) -> u64 {
    let distinct = folded[at / PER_INDEX_WORD] >> (at % PER_INDEX_WORD * 8) & 0xFF;
    folded[index_words + distinct as usize]
}

pub struct Folding {
    folded: [u64; index_words(MAX_WORDS) + MAX_DISTINCT],
}

impl Folding {
    pub const fn new() -> Folding {
        Folding { folded: [0; index_words(MAX_WORDS) + MAX_DISTINCT] }
    }

    pub fn fold(&mut self, words: &[u64]) -> Option<&[u64]> {
        if words.len() > MAX_WORDS {
            return None;
        }
        let index = index_words(words.len());
        let most = (words.len() * 4 / 5).checked_sub(index)?.min(MAX_DISTINCT);
        self.folded[..index].fill(0);
        let mut slots = [0u16; SLOTS];
        let mut distinct = 0;
        let mut last = None;
        for (at, &word) in words.iter().enumerate() {
            let id = match last {
                Some((seen, id)) if seen == word => id,
                _ => {
                    let mut slot = ((word ^ word >> 32).wrapping_mul(MIXER) >> 54) as usize;
                    loop {
                        match slots[slot] {
                            0 if distinct == most => return None,
                            0 => {
                                self.folded[index + distinct] = word;
                                distinct += 1;
                                slots[slot] = distinct as u16;
                                break distinct - 1;
                            }
                            taken if self.folded[index + usize::from(taken) - 1] == word => break usize::from(taken) - 1,
                            _ => slot = (slot + 1) % SLOTS,
                        }
                    }
                }
            };
            last = Some((word, id));
            self.folded[at / PER_INDEX_WORD] |= (id as u64) << (at % PER_INDEX_WORD * 8);
        }
        Some(&self.folded[..index + distinct])
    }
}

impl Default for Folding {
    fn default() -> Self {
        Folding::new()
    }
}
