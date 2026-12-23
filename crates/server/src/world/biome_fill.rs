use std::sync::Arc;

use calcite_protocol::write_varint;

use super::chunk_packet::write_container;
use super::{Level, Slot};

impl Level {
    pub fn fill_biomes(&mut self, (x, z): (i32, i32), resolve: impl FnMut([i32; 3], u32) -> u32) {
        let Some(Slot { chunk, packet, .. }) = self.chunks.get_mut(&(x, z)) else {
            return;
        };
        *packet = None;
        Arc::make_mut(chunk).fill_biomes(resolve);
    }

    pub fn biome_data(&self, (x, z): (i32, i32)) -> Option<Vec<u8>> {
        let Slot { chunk, .. } = self.chunks.get(&(x, z))?;
        let mut sections = Vec::new();
        for section in chunk.sections.iter() {
            write_container(&mut sections, &section.biomes);
        }
        let mut data = Vec::with_capacity(sections.len() + 5);
        write_varint(&mut data, sections.len() as i32);
        data.extend_from_slice(&sections);
        Some(data)
    }
}
