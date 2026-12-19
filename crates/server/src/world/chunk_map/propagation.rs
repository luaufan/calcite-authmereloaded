use std::cmp::min;
use std::collections::hash_map::Entry;

use super::ChunkPos;

pub struct LevelChange {
    pub pos: ChunkPos,
    pub old: u8,
    pub new: u8,
}

pub struct LevelGraph {
    absent: u8,
    sources: crate::world::pos_hash::PosMap<ChunkPos, u8>,
    levels: crate::world::pos_hash::PosMap<ChunkPos, u8>,
    changed: crate::world::pos_hash::PosMap<ChunkPos, u8>,
    raising: bool,
}

impl LevelGraph {
    pub fn new(absent: u8) -> LevelGraph {
        LevelGraph {
            absent,
            sources: Default::default(),
            levels: Default::default(),
            changed: Default::default(),
            raising: false,
        }
    }

    pub fn level(&self, pos: ChunkPos) -> u8 {
        self.levels.get(&pos).copied().unwrap_or(self.absent)
    }

    pub fn set_source(&mut self, pos: ChunkPos, level: u8) {
        let level = min(level, self.absent);
        let old = self.sources.get(&pos).copied().unwrap_or(self.absent);
        if old == level {
            return;
        }
        if level < self.absent {
            self.sources.insert(pos, level);
        } else {
            self.sources.remove(&pos);
        }
        let raises = level > old;
        let held = self.level(pos);
        if !self.raising && if raises { held < old } else { held <= level } {
            return;
        }
        self.raising |= raises;
        let lowest = self.changed.entry(pos).or_insert(self.absent);
        *lowest = min(*lowest, min(old, level));
    }

    pub fn update(&mut self, out: &mut Vec<LevelChange>) {
        if self.changed.is_empty() {
            return;
        }
        if !self.raising {
            let mut buckets: Vec<Vec<ChunkPos>> = vec![Vec::new(); usize::from(self.absent)];
            let mut old_levels: crate::world::pos_hash::PosMap<ChunkPos, u8> = Default::default();
            for (&pos, _) in &self.changed {
                let seed = self.sources.get(&pos).copied().unwrap_or(self.absent);
                let current = self.level(pos);
                if seed < current {
                    old_levels.entry(pos).or_insert(current);
                    self.levels.insert(pos, seed);
                    buckets[usize::from(seed)].push(pos);
                }
            }
            self.changed.clear();
            for level in 0..self.absent {
                let next = level + 1;
                if next >= self.absent {
                    break;
                }
                let bucket = std::mem::take(&mut buckets[usize::from(level)]);
                for pos in bucket {
                    if self.level(pos) != level {
                        continue;
                    }
                    for neighbour in neighbours(pos) {
                        let current = self.level(neighbour);
                        if next < current {
                            old_levels.entry(neighbour).or_insert(current);
                            self.levels.insert(neighbour, next);
                            buckets[usize::from(next)].push(neighbour);
                        }
                    }
                }
            }
            let mut changed: Vec<(ChunkPos, u8)> = old_levels.into_iter().collect();
            changed.sort_unstable_by_key(|&(pos, _)| pos);
            for (pos, old) in changed {
                let new = self.level(pos);
                if new != old {
                    out.push(LevelChange { pos, old, new });
                }
            }
            return;
        }
        let mut region: crate::world::pos_hash::PosMap<ChunkPos, u8> = Default::default();
        for (&(x, z), &lowest) in &self.changed {
            let reach = i32::from(self.absent) - 1 - i32::from(lowest);
            for dx in -reach..=reach {
                for dz in -reach..=reach {
                    region.insert((x + dx, z + dz), self.absent);
                }
            }
        }
        self.changed.clear();
        self.raising = false;
        let mut buckets: Vec<Vec<ChunkPos>> = vec![Vec::new(); usize::from(self.absent)];
        let positions: Vec<ChunkPos> = region.keys().copied().collect();
        for &pos in &positions {
            let mut seed = self.sources.get(&pos).copied().unwrap_or(self.absent);
            for neighbour in neighbours(pos) {
                if !region.contains_key(&neighbour) {
                    seed = min(seed, self.level(neighbour).saturating_add(1));
                }
            }
            if seed < self.absent {
                region.insert(pos, seed);
                buckets[usize::from(seed)].push(pos);
            }
        }
        for level in 0..self.absent {
            let next = level + 1;
            let bucket = std::mem::take(&mut buckets[usize::from(level)]);
            for pos in bucket {
                if region.get(&pos) != Some(&level) {
                    continue;
                }
                for neighbour in neighbours(pos) {
                    if let Some(found) = region.get_mut(&neighbour)
                        && next < *found
                    {
                        *found = next;
                        if next < self.absent {
                            buckets[usize::from(next)].push(neighbour);
                        }
                    }
                }
            }
        }
        let mut positions = positions;
        positions.sort_unstable();
        for pos in positions {
            let new = region[&pos];
            let entry = self.levels.entry(pos);
            let old = match &entry {
                Entry::Occupied(occupied) => *occupied.get(),
                Entry::Vacant(_) => self.absent,
            };
            if new == old {
                continue;
            }
            match entry {
                Entry::Occupied(mut occupied) if new < self.absent => {
                    occupied.insert(new);
                }
                Entry::Occupied(occupied) => {
                    occupied.remove();
                }
                Entry::Vacant(vacant) => {
                    vacant.insert(new);
                }
            }
            out.push(LevelChange { pos, old, new });
        }
    }
}

fn neighbours((x, z): ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz))).filter(move |&pos| pos != (x, z))
}
