use crate::affected::{ALL_NEIGHBORS, AffectedSections, edge_mask};
use crate::data_layer::DataLayer;
use crate::hash::{NodeHashSet, NodeMap};
use crate::pos::{block_to_section, nibble_index, zero_node};
use crate::slot_cache::SlotCache;

pub(crate) enum Queued {
    Own(DataLayer),
    Shared,
}

pub(crate) enum NewLayer {
    Queued,
    Fresh(DataLayer),
}

pub(crate) trait LayerStorage: Sized {
    fn create_data_layer(storage: &mut SectionStorage<Self>, section: i64) -> NewLayer;

    fn on_node_added(_storage: &mut SectionStorage<Self>, _section: i64) {}

    fn on_node_removed(_storage: &mut SectionStorage<Self>, _section: i64) {}
}

struct Slot {
    key: i64,
    layer: DataLayer,
    affected: u32,
}

pub(crate) struct SectionStorage<K> {
    pub(crate) kind: K,
    pub(crate) states: NodeMap<u8>,
    index: NodeMap<u32>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    cache: SlotCache,
    pub(crate) queued: NodeMap<Queued>,
    pub(crate) to_remove: NodeHashSet,
    columns_with_sources: NodeHashSet,
    pub(crate) retained: NodeHashSet,
    affected: AffectedSections,
    dirty: Vec<u32>,
    pub(crate) has_inconsistencies: bool,
}

impl<K> SectionStorage<K> {
    pub(crate) fn new(kind: K) -> Self {
        SectionStorage {
            kind,
            states: NodeMap::default(),
            index: NodeMap::default(),
            slots: Vec::new(),
            free: Vec::new(),
            cache: SlotCache::new(),
            queued: NodeMap::default(),
            to_remove: NodeHashSet::default(),
            columns_with_sources: NodeHashSet::default(),
            retained: NodeHashSet::default(),
            affected: AffectedSections::default(),
            dirty: Vec::new(),
            has_inconsistencies: false,
        }
    }

    #[inline(always)]
    pub(crate) fn slot(&mut self, section: i64) -> Option<u32> {
        if let Some(cached) = self.cache.get(section) {
            return cached;
        }
        let slot = self.index.get(&section).copied();
        self.cache.put(section, slot);
        slot
    }

    #[inline(always)]
    pub(crate) fn storing(&mut self, section: i64) -> bool {
        self.slot(section).is_some()
    }

    #[inline]
    pub(crate) fn layer(&self, section: i64) -> Option<&DataLayer> {
        self.index.get(&section).map(|&slot| &self.slots[slot as usize].layer)
    }

    pub(crate) fn shared_layer(&mut self, section: i64) -> Option<DataLayer> {
        let layer = self.layer_mut(section)?;
        layer.share_uniform();
        Some(layer.clone())
    }

    #[inline]
    pub(crate) fn layer_mut(&mut self, section: i64) -> Option<&mut DataLayer> {
        let slot = self.slot(section)?;
        Some(&mut self.slots[slot as usize].layer)
    }

    #[inline(always)]
    pub(crate) fn level(&self, slot: u32, index: usize) -> u8 {
        self.slots[slot as usize].layer.get_index(index)
    }

    #[inline(always)]
    pub(crate) fn set_level(&mut self, slot: u32, index: usize, level: u8) {
        self.slots[slot as usize].layer.set_index(index, level);
        self.mark_affected(slot, edge_mask(index));
    }

    #[inline(always)]
    pub(crate) fn set_level_raw(&mut self, slot: u32, index: usize, level: u8) {
        self.slots[slot as usize].layer.set_index(index, level);
    }

    #[inline(always)]
    pub(crate) fn mark_affected(&mut self, slot: u32, mask: u32) {
        let entry = &mut self.slots[slot as usize];
        if entry.affected == 0 {
            self.dirty.push(slot);
        }
        entry.affected |= mask;
    }

    pub(crate) fn stored_level(&mut self, node: i64) -> u8 {
        let slot = self.slot(block_to_section(node)).expect("light is only read in sections that store it");
        self.level(slot, nibble_index(node))
    }

    pub(crate) fn set_stored_level(&mut self, node: i64, level: u8) {
        let slot = self.slot(block_to_section(node)).expect("light is only written in sections that store it");
        self.set_level(slot, nibble_index(node), level);
    }

    pub(crate) fn insert_layer(&mut self, section: i64, layer: DataLayer) {
        if let Some(&slot) = self.index.get(&section) {
            self.slots[slot as usize].layer = layer;
            return;
        }
        let entry = Slot { key: section, layer, affected: 0 };
        let slot = match self.free.pop() {
            Some(slot) => {
                self.slots[slot as usize] = entry;
                slot
            }
            None => {
                self.slots.push(entry);
                (self.slots.len() - 1) as u32
            }
        };
        self.index.insert(section, slot);
        self.cache.invalidate();
    }

    pub(crate) fn remove_layer(&mut self, section: i64) -> Option<DataLayer> {
        let slot = self.index.remove(&section)?;
        self.cache.invalidate();
        let entry = &mut self.slots[slot as usize];
        let mask = std::mem::take(&mut entry.affected);
        if mask != 0 {
            self.affected.mark(entry.key, mask);
        }
        let layer = std::mem::take(&mut entry.layer);
        self.free.push(slot);
        Some(layer)
    }

    pub(crate) fn clear_cache(&mut self) {
        self.cache.invalidate();
    }

    pub(crate) fn light_on_in_section(&self, section: i64) -> bool {
        self.columns_with_sources.contains(&zero_node(section))
    }

    pub(crate) fn set_light_enabled(&mut self, column: i64, enable: bool) {
        if enable {
            self.columns_with_sources.insert(column);
        } else {
            self.columns_with_sources.remove(&column);
        }
    }

    pub(crate) fn retain_data(&mut self, column: i64, retain: bool) {
        if retain {
            self.retained.insert(column);
        } else {
            self.retained.remove(&column);
        }
    }

    pub(crate) fn queue_section_data(&mut self, section: i64, data: Option<DataLayer>) {
        match data {
            Some(mut layer) => {
                layer.share_uniform();
                self.queued.insert(section, Queued::Own(layer));
                self.has_inconsistencies = true;
            }
            None => {
                self.queued.remove(&section);
            }
        }
    }

    pub(crate) fn queued_layer(&self, section: i64) -> Option<&DataLayer> {
        match self.queued.get(&section) {
            Some(Queued::Own(layer)) => Some(layer),
            Some(Queued::Shared) | None => None,
        }
    }

    pub(crate) fn data_layer_data(&self, section: i64) -> Option<&DataLayer> {
        match self.queued.get(&section) {
            Some(Queued::Own(layer)) => Some(layer),
            Some(Queued::Shared) | None => self.layer(section),
        }
    }

    pub(crate) fn mark_section_and_neighbors_affected(&mut self, section: i64) {
        let slot = *self.index.get(&section).expect("a section is marked once it stores light");
        self.mark_affected(slot, ALL_NEIGHBORS);
    }

    pub(crate) fn collect_affected(&mut self) {
        for slot in self.dirty.drain(..) {
            let entry = &mut self.slots[slot as usize];
            let mask = std::mem::take(&mut entry.affected);
            if mask == 0 {
                continue;
            }
            entry.layer.share_uniform();
            self.affected.mark(entry.key, mask);
        }
    }

    pub(crate) fn take_affected(&mut self) -> Vec<i64> {
        self.collect_affected();
        self.affected.take()
    }
}
