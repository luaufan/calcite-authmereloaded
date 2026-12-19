use calcite_lighting::{ColumnLight, LightLayer};
use calcite_worldgen::feature::RegionLight;

use super::super::Level;
use super::super::blocks::Pos;
use super::super::chunk_map::ChunkPos;

const FULL_SKY: i32 = 15;

pub struct RegionLightView {
    columns: Vec<(ChunkPos, ColumnLight)>,
    has_sky: bool,
}

impl RegionLightView {
    fn column(&self, [x, _, z]: Pos) -> Option<&ColumnLight> {
        let chunk = (x >> 4, z >> 4);
        self.columns.iter().find(|(pos, _)| *pos == chunk).map(|(_, column)| column)
    }
}

impl RegionLight for RegionLightView {
    fn block_light(&self, pos: Pos) -> i32 {
        self.column(pos).map_or(0, |column| i32::from(column.light_value(LightLayer::Block, pos)))
    }

    fn raw_brightness(&self, pos: Pos) -> i32 {
        let unknown = if self.has_sky { FULL_SKY } else { 0 };
        self.column(pos).map_or(unknown, |column| column.raw_brightness(pos, 0))
    }
}

impl Level {
    pub(in crate::world) fn region_light(&self, (x, z): ChunkPos) -> RegionLightView {
        let columns = (-1..=1)
            .flat_map(|dz| (-1..=1).map(move |dx| (x + dx, z + dz)))
            .filter_map(|pos| self.light.column(pos).map(|col| (pos, col.clone())))
            .collect();
        RegionLightView { columns, has_sky: self.light.has_sky_light() }
    }
}
