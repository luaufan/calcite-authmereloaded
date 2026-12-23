type ChunkPos = (i32, i32);

const SIDE_BITS: u32 = 6;
const SIDE: i32 = 1 << SIDE_BITS;

pub struct ChunkStamps {
    marks: Box<[u64]>,
}

impl Default for ChunkStamps {
    fn default() -> ChunkStamps {
        ChunkStamps { marks: vec![0; 1 << (2 * SIDE_BITS)].into_boxed_slice() }
    }
}

impl ChunkStamps {
    pub fn mark(&mut self, pos: ChunkPos, clock: u64) {
        self.marks[slot(pos)] = clock;
    }

    pub fn quiet_since(&self, pos: ChunkPos, clock: u64) -> bool {
        self.marks[slot(pos)] <= clock
    }
}

fn slot((x, z): ChunkPos) -> usize {
    ((x & (SIDE - 1)) << SIDE_BITS | (z & (SIDE - 1))) as usize
}

#[cfg(test)]
mod tests {
    use super::ChunkStamps;

    #[test]
    fn a_change_is_seen_only_by_its_own_chunk() {
        let mut stamps = ChunkStamps::default();
        stamps.mark((-3, 7), 12);
        assert!(!stamps.quiet_since((-3, 7), 11));
        assert!(stamps.quiet_since((-3, 7), 12));
        assert!(stamps.quiet_since((-2, 7), 0));
        assert!(!stamps.quiet_since((-3 + 64, 7), 11));
    }
}
