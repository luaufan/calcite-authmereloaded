use std::mem;

use calcite_lighting::LightLayer;

#[derive(Clone, Default)]
pub struct SectionBits(Vec<u64>);

impl SectionBits {
    pub fn insert(&mut self, index: usize) -> bool {
        let word = index / 64;
        if self.0.len() <= word {
            self.0.resize(word + 1, 0);
        }
        let bit = 1 << (index % 64);
        let fresh = self.0[word] & bit == 0;
        self.0[word] |= bit;
        fresh
    }

    pub fn contains(&self, index: usize) -> bool {
        self.0.get(index / 64).is_some_and(|word| word >> (index % 64) & 1 == 1)
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&word| word == 0)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self.0.iter().flat_map(|word| word.to_le_bytes()).collect();
        while bytes.last() == Some(&0) {
            bytes.pop();
        }
        bytes
    }
}

#[derive(Default)]
pub struct Filters {
    pub sky: SectionBits,
    pub block: SectionBits,
}

#[derive(Default)]
pub struct LightChanges {
    filters: crate::world::pos_hash::PosMap<(i32, i32), Filters>,
    holders: Vec<(i32, i32)>,
    listed: crate::world::pos_hash::PosSet<(i32, i32)>,
}

impl LightChanges {
    pub fn section_changed(&mut self, layer: LightLayer, chunk: (i32, i32), index: usize) {
        let filters = self.filters.entry(chunk).or_default();
        let filter = match layer {
            LightLayer::Sky => &mut filters.sky,
            LightLayer::Block => &mut filters.block,
        };
        if filter.insert(index) && self.listed.insert(chunk) {
            self.holders.push(chunk);
        }
    }

    pub fn take_holders(&mut self) -> Vec<(i32, i32)> {
        self.listed.clear();
        mem::take(&mut self.holders)
    }

    pub fn take_filters(&mut self, chunk: (i32, i32)) -> Option<Filters> {
        self.filters
            .remove(&chunk)
            .filter(|filters| !filters.sky.is_empty() || !filters.block.is_empty())
    }
}
