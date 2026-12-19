use calcite_data::BlockState;

use crate::affected::edge_mask;
use crate::chunk::{ChunkBlocks, ChunkCache, LightChunkGetter};
use crate::data_layer::DataLayer;
use crate::node_set::NodeSet;
use crate::occlusion::{opacity, shape_occludes};
use crate::pos::{Direction, Node, block_node, column_node, index_neighbor, section_node, section_x, section_y, section_z};
use crate::queue::{
    Queue, from_level, increase_skip_one_direction, is_from_empty_shape, is_increase_from_emission, propagates,
};
use crate::storage::{LayerStorage, SectionStorage};

const CHECK_CAPACITY: usize = 512;

pub(crate) trait LayerKind: LayerStorage {
    fn check_node<G: LightChunkGetter>(engine: &mut LightEngine<Self>, chunks: &mut ChunkCache<G>, node: i64);

    fn propagate_increase<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
        level: u8,
    );

    fn propagate_decrease<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
    );
}

pub(crate) struct Source {
    pub(crate) node: Node,
    pub(crate) slot: Option<u32>,
    pub(crate) index: usize,
}

impl Source {
    #[inline(always)]
    pub(crate) fn is_interior(&self) -> bool {
        let lx = self.index & 15;
        let lz = (self.index >> 4) & 15;
        let ly = self.index >> 8;
        lx.wrapping_sub(1) < 14 && lz.wrapping_sub(1) < 14 && ly.wrapping_sub(1) < 14
    }
}

pub(crate) struct LightEngine<K> {
    pub(crate) storage: SectionStorage<K>,
    to_check: NodeSet,
    checking: Vec<i64>,
    pub(crate) decreases: Queue,
    pub(crate) increases: Queue,
}

impl<K: LayerKind> LightEngine<K> {
    pub(crate) fn new(kind: K) -> Self {
        LightEngine {
            storage: SectionStorage::new(kind),
            to_check: NodeSet::new(CHECK_CAPACITY),
            checking: Vec::new(),
            decreases: Queue::default(),
            increases: Queue::default(),
        }
    }

    pub(crate) fn check_block(&mut self, x: i32, y: i32, z: i32) {
        self.to_check.insert(block_node(x, y, z));
    }

    #[inline(always)]
    pub(crate) fn enqueue_decrease(&mut self, node: i64, entry: u16) {
        self.decreases.push(node, entry);
    }

    #[inline(always)]
    pub(crate) fn enqueue_increase(&mut self, node: i64, entry: u16) {
        self.increases.push(node, entry);
    }

    #[inline(always)]
    fn source(&mut self, packed: i64) -> Source {
        let node = Node::unpack(packed);
        Source { node, slot: self.storage.slot(node.section()), index: node.index() }
    }

    #[inline(always)]
    pub(crate) fn neighbor(&mut self, from: &Source, direction: Direction) -> (Node, Option<(u32, usize)>) {
        let to = from.node.step(direction);
        let at = match index_neighbor(from.index, direction) {
            Some(index) => from.slot.map(|slot| (slot, index)),
            None => self.storage.slot(to.section()).map(|slot| (slot, to.index())),
        };
        (to, at)
    }

    #[inline(always)]
    pub(crate) fn propagate_increase_interior<G: LightChunkGetter>(
        &mut self,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
        level: u8,
    ) {
        let empty_from = is_from_empty_shape(entry);
        if empty_from && chunks.section_has_only_air(from.node) {
            self.propagate_increase_interior_air(from, entry, level);
            return;
        }
        let Some(slot) = from.slot else {
            return;
        };
        let (chunk, bedrock) = chunks.chunk_at(from.node.x >> 4, from.node.z >> 4);
        let base_idx = from.index;
        let fx = from.node.x & 15;
        let fy = from.node.y;
        let fz = from.node.z & 15;
        let mut from_state = None;
        let mut affected = 0u32;
        let dirs = [
            (Direction::Down, base_idx - 256, fx, fy - 1, fz),
            (Direction::Up, base_idx + 256, fx, fy + 1, fz),
            (Direction::North, base_idx - 16, fx, fy, fz - 1),
            (Direction::South, base_idx + 16, fx, fy, fz + 1),
            (Direction::West, base_idx - 1, fx - 1, fy, fz),
            (Direction::East, base_idx + 1, fx + 1, fy, fz),
        ];
        for (direction, to_index, tx, ty, tz) in dirs {
            if !propagates(entry, direction) {
                continue;
            }
            let to_level = self.storage.level(slot, to_index);
            if level <= to_level + 1 {
                continue;
            }
            let to_block = match chunk {
                Some(c) => c.block_state(tx, ty, tz),
                None => bedrock,
            };
            if to_block.is_air() && empty_from {
                let new_level = level - 1;
                self.storage.set_level_raw(slot, to_index, new_level);
                affected |= edge_mask(to_index);
                if new_level > 1 {
                    self.enqueue_increase(
                        from.node.step(direction).pack(),
                        increase_skip_one_direction(new_level, true, direction.opposite()),
                    );
                }
                continue;
            }
            let to_state = to_block.light();
            let new_level = i32::from(level) - i32::from(opacity(to_state));
            if new_level <= i32::from(to_level) {
                continue;
            }
            let from_light = *from_state.get_or_insert_with(|| {
                if empty_from {
                    BlockState::AIR.light()
                } else {
                    match chunk {
                        Some(c) => c.block_state(fx, fy, fz).light(),
                        None => bedrock.light(),
                    }
                }
            });
            if shape_occludes(from_light, to_state, direction) {
                continue;
            }
            let new_level = new_level as u8;
            self.storage.set_level_raw(slot, to_index, new_level);
            affected |= edge_mask(to_index);
            if new_level > 1 {
                self.enqueue_increase(
                    from.node.step(direction).pack(),
                    increase_skip_one_direction(new_level, to_state.is_empty_shape(), direction.opposite()),
                );
            }
        }
        if affected != 0 {
            self.storage.mark_affected(slot, affected);
        }
    }

    #[inline(always)]
    fn propagate_increase_interior_air(&mut self, from: &Source, entry: u16, level: u8) {
        let Some(slot) = from.slot else {
            return;
        };
        let new_level = level - 1;
        let base_idx = from.index;
        let mut affected = 0u32;
        let dirs = [
            (Direction::Down, base_idx - 256),
            (Direction::Up, base_idx + 256),
            (Direction::North, base_idx - 16),
            (Direction::South, base_idx + 16),
            (Direction::West, base_idx - 1),
            (Direction::East, base_idx + 1),
        ];
        for (direction, to_index) in dirs {
            if !propagates(entry, direction) {
                continue;
            }
            let to_level = self.storage.level(slot, to_index);
            if level <= to_level + 1 {
                continue;
            }
            self.storage.set_level_raw(slot, to_index, new_level);
            affected |= edge_mask(to_index);
            if new_level > 1 {
                self.enqueue_increase(
                    from.node.step(direction).pack(),
                    increase_skip_one_direction(new_level, true, direction.opposite()),
                );
            }
        }
        if affected != 0 {
            self.storage.mark_affected(slot, affected);
        }
    }

    pub(crate) fn has_light_work(&self) -> bool {
        self.storage.has_inconsistencies || !self.to_check.is_empty() || !self.decreases.is_empty() || !self.increases.is_empty()
    }

    pub(crate) fn run_light_updates<G: LightChunkGetter>(&mut self, getter: &G) -> usize {
        let mut chunks = ChunkCache::new(getter);
        let mut checking = std::mem::take(&mut self.checking);
        checking.clear();
        checking.extend(self.to_check.iter());
        for &node in &checking {
            K::check_node(self, &mut chunks, node);
        }
        self.checking = checking;
        self.to_check.clear();
        self.to_check.trim(CHECK_CAPACITY);
        let mut count = 0;
        while let Some((node, entry)) = self.decreases.pop() {
            count += 1;
            let from = self.source(node);
            K::propagate_decrease(self, &mut chunks, &from, entry);
        }
        while let Some((node, entry)) = self.increases.pop() {
            count += 1;
            let from = self.source(node);
            let slot = from.slot.expect("light is only read in sections that store it");
            let target = from_level(entry);
            let mut level = self.storage.level(slot, from.index);
            if is_increase_from_emission(entry) && level < target {
                self.storage.set_level(slot, from.index, target);
                level = target;
            }
            if level == target {
                K::propagate_increase(self, &mut chunks, &from, entry, level);
            }
        }
        self.storage.mark_new_inconsistencies();
        self.storage.collect_affected();
        count
    }

    pub(crate) fn update_section_status(&mut self, x: i32, y: i32, z: i32, empty: bool) {
        self.storage.update_section_status(section_node(x, y, z), empty);
    }

    pub(crate) fn queue_section_data(&mut self, x: i32, y: i32, z: i32, data: Option<DataLayer>) {
        self.storage.queue_section_data(section_node(x, y, z), data);
    }

    pub(crate) fn retain_data(&mut self, chunk_x: i32, chunk_z: i32, retain: bool) {
        self.storage.retain_data(column_node(chunk_x, chunk_z), retain);
    }

    pub(crate) fn data_layer(&self, x: i32, y: i32, z: i32) -> Option<&DataLayer> {
        self.storage.data_layer_data(section_node(x, y, z))
    }

    pub(crate) fn take_light_updates(&mut self) -> Vec<[i32; 3]> {
        let mut sections: Vec<[i32; 3]> = self
            .storage
            .take_affected()
            .into_iter()
            .map(|section| [section_x(section), section_y(section), section_z(section)])
            .collect();
        sections.sort_unstable();
        sections
    }
}
