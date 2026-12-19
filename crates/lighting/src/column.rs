use crate::data_layer::DataLayer;
use crate::level::{LightLayer, combine_brightness};
use crate::pos::{block_node, block_to_section, section_y};
use crate::sky_storage::sky_light_value;

#[derive(Clone)]
struct SkyColumn {
    bounds: [i32; 2],
    layers: Vec<Option<DataLayer>>,
}

#[derive(Clone)]
pub struct ColumnLight {
    min_section: i32,
    block: Vec<Option<DataLayer>>,
    sky: Option<SkyColumn>,
    queued: Vec<(LightLayer, i32, DataLayer)>,
}

impl ColumnLight {
    pub(crate) fn new(
        min_section: i32,
        block: Vec<Option<DataLayer>>,
        sky: Option<([i32; 2], Vec<Option<DataLayer>>)>,
        queued: Vec<(LightLayer, i32, DataLayer)>,
    ) -> ColumnLight {
        ColumnLight { min_section, block, sky: sky.map(|(bounds, layers)| SkyColumn { bounds, layers }), queued }
    }

    pub fn min_section(&self) -> i32 {
        self.min_section
    }

    pub fn has_sky_light(&self) -> bool {
        self.sky.is_some()
    }

    pub fn data_layer(&self, layer: LightLayer, section_y: i32) -> Option<&DataLayer> {
        if let Some((_, _, queued)) = self.queued.iter().find(|(kind, y, _)| *kind == layer && *y == section_y) {
            return Some(queued);
        }
        let index = usize::try_from(section_y - self.min_section).ok()?;
        match layer {
            LightLayer::Block => self.block.get(index)?.as_ref(),
            LightLayer::Sky => self.sky.as_ref()?.layers.get(index)?.as_ref(),
        }
    }

    fn layer(layers: &[Option<DataLayer>], min_section: i32, section: i64) -> Option<&DataLayer> {
        let index = usize::try_from(section_y(section) - min_section).ok()?;
        layers.get(index)?.as_ref()
    }

    pub fn light_value(&self, layer: LightLayer, [x, y, z]: [i32; 3]) -> u8 {
        let node = block_node(x, y, z);
        match layer {
            LightLayer::Block => {
                let stored = ColumnLight::layer(&self.block, self.min_section, block_to_section(node));
                stored.map_or(0, |layer| layer.get(x & 15, y & 15, z & 15))
            }
            LightLayer::Sky => self.sky.as_ref().map_or(0, |sky| {
                sky_light_value(node, sky.bounds, |section| ColumnLight::layer(&sky.layers, self.min_section, section))
            }),
        }
    }

    pub fn raw_brightness(&self, position: [i32; 3], sky_dampen: i32) -> i32 {
        let sky = self.sky.is_some().then(|| self.light_value(LightLayer::Sky, position));
        combine_brightness(sky, self.light_value(LightLayer::Block, position), sky_dampen)
    }
}
