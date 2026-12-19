use calcite_data::{BlockState, LightProperties};

use crate::chunk::{ChunkCache, LightChunkGetter, for_each_light_source};
use crate::engine::{LayerKind, LightEngine, Source};
use crate::occlusion::{opacity, shape_occludes};
use crate::pos::{Direction, Node, block_node, block_to_section, column_node, nibble_index, node_x, node_y, node_z};
use crate::queue::{
    PULL_LIGHT_IN, decrease_all_directions, decrease_skip_one_direction, from_level, increase_from_emission,
    increase_only_one_direction, increase_skip_one_direction, is_from_empty_shape, propagates,
};
use crate::storage::{LayerStorage, NewLayer, SectionStorage};

pub(crate) struct BlockLayer;

impl LayerStorage for BlockLayer {
    fn create_data_layer(storage: &mut SectionStorage<Self>, section: i64) -> NewLayer {
        if storage.queued.contains_key(&section) { NewLayer::Queued } else { NewLayer::Fresh(Default::default()) }
    }
}

fn emission(engine: &LightEngine<BlockLayer>, section: i64, state: LightProperties) -> u8 {
    let emission = state.emission();
    if emission > 0 && engine.storage.light_on_in_section(section) { emission } else { 0 }
}

impl LayerKind for BlockLayer {
    fn check_node<G: LightChunkGetter>(engine: &mut LightEngine<Self>, chunks: &mut ChunkCache<G>, node: i64) {
        let section = block_to_section(node);
        let Some(slot) = engine.storage.slot(section) else {
            return;
        };
        let state = chunks.state(Node::unpack(node)).light();
        let emission = emission(engine, section, state);
        let index = nibble_index(node);
        let old_level = engine.storage.level(slot, index);
        if emission < old_level {
            engine.storage.set_level(slot, index, 0);
            engine.enqueue_decrease(node, decrease_all_directions(old_level));
        } else {
            engine.enqueue_decrease(node, PULL_LIGHT_IN);
        }
        if emission > 0 {
            engine.enqueue_increase(node, increase_from_emission(emission, state.is_empty_shape()));
        }
    }

    fn propagate_increase<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
        level: u8,
    ) {
        if from.is_interior() {
            engine.propagate_increase_interior(chunks, from, entry, level);
            return;
        }
        let mut from_state = None;
        for direction in Direction::ALL {
            if !propagates(entry, direction) {
                continue;
            }
            let (to, Some((slot, to_index))) = engine.neighbor(from, direction) else {
                continue;
            };
            let to_level = engine.storage.level(slot, to_index);
            if level <= to_level + 1 {
                continue;
            }
            let to_block = chunks.state(to);
            if to_block.is_air() && is_from_empty_shape(entry) {
                let new_level = level - 1;
                engine.storage.set_level(slot, to_index, new_level);
                if new_level > 1 {
                    engine.enqueue_increase(
                        to.pack(),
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
                if is_from_empty_shape(entry) { BlockState::AIR.light() } else { chunks.state(from.node).light() }
            });
            if shape_occludes(from_light, to_state, direction) {
                continue;
            }
            let new_level = new_level as u8;
            engine.storage.set_level(slot, to_index, new_level);
            if new_level > 1 {
                engine.enqueue_increase(
                    to.pack(),
                    increase_skip_one_direction(new_level, to_state.is_empty_shape(), direction.opposite()),
                );
            }
        }
    }

    fn propagate_decrease<G: LightChunkGetter>(
        engine: &mut LightEngine<Self>,
        chunks: &mut ChunkCache<G>,
        from: &Source,
        entry: u16,
    ) {
        let old_level = from_level(entry);
        for direction in Direction::ALL {
            if !propagates(entry, direction) {
                continue;
            }
            let (to, Some((slot, to_index))) = engine.neighbor(from, direction) else {
                continue;
            };
            let to_level = engine.storage.level(slot, to_index);
            if to_level == 0 {
                continue;
            }
            if to_level < old_level {
                let to_state = chunks.state(to).light();
                let to_emission = emission(engine, to.section(), to_state);
                engine.storage.set_level(slot, to_index, 0);
                if to_emission < to_level {
                    engine.enqueue_decrease(to.pack(), decrease_skip_one_direction(to_level, direction.opposite()));
                }
                if to_emission > 0 {
                    engine.enqueue_increase(to.pack(), increase_from_emission(to_emission, to_state.is_empty_shape()));
                }
            } else {
                engine.enqueue_increase(to.pack(), increase_only_one_direction(to_level, false, direction.opposite()));
            }
        }
    }
}

impl LightEngine<BlockLayer> {
    pub(crate) fn propagate_light_sources<G: LightChunkGetter>(&mut self, getter: &G, chunk_x: i32, chunk_z: i32) {
        self.storage.set_light_enabled(column_node(chunk_x, chunk_z), true);
        let Some(blocks) = getter.blocks(chunk_x, chunk_z) else {
            return;
        };
        for_each_light_source(&blocks, chunk_x, chunk_z, |x, y, z, state| {
            let state = state.light();
            self.enqueue_increase(block_node(x, y, z), increase_from_emission(state.emission(), state.is_empty_shape()));
        });
    }

    pub(crate) fn light_value(&self, node: i64) -> u8 {
        let x = node_x(node) & 15;
        let y = node_y(node) & 15;
        let z = node_z(node) & 15;
        self.storage.layer(block_to_section(node)).map_or(0, |layer| layer.get(x, y, z))
    }
}
