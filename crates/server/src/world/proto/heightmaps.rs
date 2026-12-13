use calcite_data::BlockState;
use calcite_world::{Chunk, HeightmapKind};

use crate::world::chunk_map::ChunkStatus;


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heightmap {
    WorldSurfaceWg,
    WorldSurface,
    OceanFloorWg,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

const WORLDGEN: [Heightmap; 2] = [Heightmap::WorldSurfaceWg, Heightmap::OceanFloorWg];
const FINAL: [Heightmap; 4] = [
    Heightmap::OceanFloor,
    Heightmap::WorldSurface,
    Heightmap::MotionBlocking,
    Heightmap::MotionBlockingNoLeaves,
];

impl Heightmap {
    pub const ALL: [Heightmap; 6] = [
        Heightmap::WorldSurfaceWg,
        Heightmap::WorldSurface,
        Heightmap::OceanFloorWg,
        Heightmap::OceanFloor,
        Heightmap::MotionBlocking,
        Heightmap::MotionBlockingNoLeaves,
    ];

    pub fn after(status: ChunkStatus) -> &'static [Heightmap] {
        if status >= ChunkStatus::Terrain { &FINAL } else { &WORLDGEN }
    }

    pub fn key(self) -> &'static str {
        match self {
            Heightmap::WorldSurfaceWg => "WORLD_SURFACE_WG",
            Heightmap::WorldSurface => "WORLD_SURFACE",
            Heightmap::OceanFloorWg => "OCEAN_FLOOR_WG",
            Heightmap::OceanFloor => "OCEAN_FLOOR",
            Heightmap::MotionBlocking => "MOTION_BLOCKING",
            Heightmap::MotionBlockingNoLeaves => "MOTION_BLOCKING_NO_LEAVES",
        }
    }

    pub fn final_kind(self) -> Option<HeightmapKind> {
        match self {
            Heightmap::WorldSurface => Some(HeightmapKind::WorldSurface),
            Heightmap::OceanFloor => Some(HeightmapKind::OceanFloor),
            Heightmap::MotionBlocking => Some(HeightmapKind::MotionBlocking),
            Heightmap::MotionBlockingNoLeaves => Some(HeightmapKind::MotionBlockingNoLeaves),
            Heightmap::WorldSurfaceWg | Heightmap::OceanFloorWg => None,
        }
    }

    pub fn is_opaque(self, state: BlockState) -> bool {
        match self {
            Heightmap::WorldSurfaceWg | Heightmap::WorldSurface => !state.is_air(),
            Heightmap::OceanFloorWg | Heightmap::OceanFloor => state.blocks_motion_in_heightmap(),
            Heightmap::MotionBlocking => state.blocks_motion_in_heightmap() || state.has_fluid(),
            Heightmap::MotionBlockingNoLeaves => state.blocks_motion_in_heightmap_no_leaves() || state.has_fluid(),
        }
    }

    pub fn prime(self, chunk: &Chunk) -> Vec<u64> {
        let top = chunk
            .sections
            .iter()
            .rposition(|section| !section.has_only_air())
            .map_or(chunk.min_y, |section| chunk.min_y + section as i32 * 16 + 16);
        let packing = chunk.height_packing();
        let mut longs = vec![0; packing.longs()];
        for z in 0..16 {
            for x in 0..16 {
                let found = (chunk.min_y..top)
                    .rev()
                    .find(|&y| self.is_opaque(chunk.block(x, y, z)))
                    .map_or(0, |y| (y + 1 - chunk.min_y) as u64);
                packing.set(&mut longs, x + z * 16, found);
            }
        }
        longs
    }
}
