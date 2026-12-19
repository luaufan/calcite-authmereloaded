use crate::block::BlockLayer;
use crate::chunk::LightChunkGetter;
use crate::column::ColumnLight;
use crate::data_layer::DataLayer;
use crate::engine::LightEngine;
use crate::pos::{block_node, column_node, section_node};
use crate::sky_storage::SkyLayer;

pub(crate) fn combine_brightness(sky: Option<u8>, block: u8, sky_dampen: i32) -> i32 {
    sky.map_or(0, |sky| i32::from(sky) - sky_dampen).max(i32::from(block))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightLayer {
    Block,
    Sky,
}

pub struct LevelLightEngine {
    min_section_y: i32,
    section_count: i32,
    block: LightEngine<BlockLayer>,
    sky: Option<LightEngine<SkyLayer>>,
}

impl LevelLightEngine {
    pub fn new(min_y: i32, height: i32, has_sky_light: bool) -> LevelLightEngine {
        LevelLightEngine {
            min_section_y: min_y >> 4,
            section_count: height >> 4,
            block: LightEngine::new(BlockLayer),
            sky: has_sky_light.then(|| LightEngine::new(SkyLayer::new())),
        }
    }

    pub fn has_sky_light(&self) -> bool {
        self.sky.is_some()
    }

    pub fn min_section_y(&self) -> i32 {
        self.min_section_y
    }

    pub fn section_count(&self) -> i32 {
        self.section_count
    }

    pub fn min_light_section(&self) -> i32 {
        self.min_section_y - 1
    }

    pub fn max_light_section(&self) -> i32 {
        self.min_light_section() + self.section_count + 2
    }

    pub fn check_block(&mut self, x: i32, y: i32, z: i32) {
        self.block.check_block(x, y, z);
        if let Some(sky) = &mut self.sky {
            sky.check_block(x, y, z);
        }
    }

    pub fn has_light_work(&self) -> bool {
        self.sky.as_ref().is_some_and(LightEngine::has_light_work) || self.block.has_light_work()
    }

    pub fn run_light_updates<G: LightChunkGetter>(&mut self, chunks: &G) -> [usize; 2] {
        let block = self.block.run_light_updates(chunks);
        let sky = self.sky.as_mut().map_or(0, |sky| sky.run_light_updates(chunks));
        [block, sky]
    }

    pub fn update_section_status(&mut self, x: i32, y: i32, z: i32, empty: bool) {
        self.block.update_section_status(x, y, z, empty);
        if let Some(sky) = &mut self.sky {
            sky.update_section_status(x, y, z, empty);
        }
    }

    pub fn set_light_enabled<G: LightChunkGetter>(&mut self, chunks: &G, chunk_x: i32, chunk_z: i32, enable: bool) {
        self.block.storage.set_light_enabled(column_node(chunk_x, chunk_z), enable);
        if let Some(sky) = &mut self.sky {
            sky.set_sky_light_enabled(chunks, chunk_x, chunk_z, enable);
        }
    }

    pub fn propagate_light_sources<G: LightChunkGetter>(&mut self, chunks: &G, chunk_x: i32, chunk_z: i32) {
        self.block.propagate_light_sources(chunks, chunk_x, chunk_z);
        if let Some(sky) = &mut self.sky {
            sky.propagate_sky_sources(chunks, chunk_x, chunk_z);
        }
    }

    pub fn queue_section_data(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, data: Option<DataLayer>) {
        match layer {
            LightLayer::Block => self.block.queue_section_data(x, y, z, data),
            LightLayer::Sky => {
                if let Some(sky) = &mut self.sky {
                    sky.queue_section_data(x, y, z, data);
                }
            }
        }
    }

    pub fn retain_data(&mut self, chunk_x: i32, chunk_z: i32, retain: bool) {
        self.block.retain_data(chunk_x, chunk_z, retain);
        if let Some(sky) = &mut self.sky {
            sky.retain_data(chunk_x, chunk_z, retain);
        }
    }

    pub fn data_layer(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> Option<&DataLayer> {
        match layer {
            LightLayer::Block => self.block.data_layer(x, y, z),
            LightLayer::Sky => self.sky.as_ref()?.data_layer(x, y, z),
        }
    }

    pub fn light_value(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> u8 {
        let node = block_node(x, y, z);
        match layer {
            LightLayer::Block => self.block.light_value(node),
            LightLayer::Sky => self.sky.as_ref().map_or(0, |sky| sky.storage.light_value(node)),
        }
    }

    pub fn raw_brightness(&self, x: i32, y: i32, z: i32, sky_dampen: i32) -> i32 {
        let sky = self.sky.is_some().then(|| self.light_value(LightLayer::Sky, x, y, z));
        combine_brightness(sky, self.light_value(LightLayer::Block, x, y, z), sky_dampen)
    }

    pub fn column_light(&mut self, chunk_x: i32, chunk_z: i32) -> ColumnLight {
        let min_y = self.min_light_section();
        let sections = min_y..=self.max_light_section();
        let mut queued = Vec::new();
        let block = sections
            .clone()
            .map(|y| {
                let node = section_node(chunk_x, y, chunk_z);
                if let Some(layer) = self.block.storage.queued_layer(node) {
                    queued.push((LightLayer::Block, y, layer.clone()));
                }
                self.block.storage.shared_layer(node)
            })
            .collect();
        let sky = self.sky.as_mut().map(|sky| {
            let layers = sections
                .map(|y| {
                    let node = section_node(chunk_x, y, chunk_z);
                    if let Some(layer) = sky.storage.queued_layer(node) {
                        queued.push((LightLayer::Sky, y, layer.clone()));
                    }
                    sky.storage.shared_layer(node)
                })
                .collect();
            (sky.storage.column_bounds(column_node(chunk_x, chunk_z)), layers)
        });
        ColumnLight::new(min_y, block, sky, queued)
    }

    pub fn light_on_in_column(&self, chunk_x: i32, chunk_z: i32) -> bool {
        let column = column_node(chunk_x, chunk_z);
        self.block.storage.light_on_in_section(column)
            && self.sky.as_ref().is_none_or(|sky| sky.storage.light_on_in_section(column))
    }

    pub fn take_light_updates(&mut self, layer: LightLayer) -> Vec<[i32; 3]> {
        match layer {
            LightLayer::Block => self.block.take_light_updates(),
            LightLayer::Sky => self.sky.as_mut().map_or_else(Vec::new, LightEngine::take_light_updates),
        }
    }
}
