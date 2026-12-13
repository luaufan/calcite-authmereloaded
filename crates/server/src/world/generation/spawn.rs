use calcite_nbt::Compound;
use calcite_world::Chunk;
use calcite_worldgen::seeding::AnyRandom;
use calcite_worldgen::template::Conditions;

use super::Generator;
use crate::world::Level;
use crate::world::chunk_map::ChunkPos;

pub struct OriginalSpawn<'a> {
    pub level: &'a Level,
    pub chunk: &'a Chunk,
    pub biomes: &'a dyn Fn([i32; 3]) -> u32,
    pub region_random: &'a mut AnyRandom,
    pub seed: i64,
    pub pos: ChunkPos,
    pub conditions: Conditions,
}

#[derive(Default)]
pub struct SpawnedMobs {
    pub tags: Vec<Compound>,
    pub created: usize,
}

pub type SpawnOriginal = fn(OriginalSpawn) -> SpawnedMobs;

pub type SpawnDebug = fn(ChunkPos, u8) -> SpawnedMobs;

#[derive(Clone, Copy)]
pub struct OriginalMobs {
    pub spawn: SpawnOriginal,
    pub spawn_debug: SpawnDebug,
    pub spawn_mobs: bool,
}

impl Level {
    pub(super) fn spawn_original_mobs(&mut self, pos: ChunkPos, mobs: OriginalMobs) {
        if matches!(self.generator, Generator::Debug(_)) {
            self.spawn_debug_entities(pos, mobs.spawn_debug);
            return;
        }
        let Some(noise) = self.generator.worldgen() else {
            return;
        };
        if !mobs.spawn_mobs || !noise.spawns_original_mobs() {
            return;
        }
        let noise = std::sync::Arc::clone(noise);
        self.settle(pos);
        let mut region_random = noise.region_random(pos);
        let Some(mut proto) = self.protos.remove(&pos) else {
            return;
        };
        let center = &proto.chunk;
        let level: &Level = self;
        let biomes = |block: [i32; 3]| {
            let chunk = (block[0] >> 4, block[2] >> 4);
            let in_region = (chunk.0 - pos.0).abs() <= 1 && (chunk.1 - pos.1).abs() <= 1;
            match chunk == pos {
                true => center.biome(block),
                false => in_region.then(|| level.stored_biome(chunk, block)).flatten().unwrap_or_else(|| noise.uncached_biome(level.worldgen_level(), block)),
            }
        };
        let spawn = OriginalSpawn {
            level: self,
            chunk: center,
            biomes: &biomes,
            region_random: &mut region_random,
            seed: noise.seed(),
            pos,
            conditions: self.placing_conditions(),
        };
        let spawned = (mobs.spawn)(spawn);
        for tag in spawned.tags {
            proto.add_entity(tag);
        }
        self.worldgen_entities.created += spawned.created;
        self.protos.insert(pos, proto);
    }

    fn spawn_debug_entities(&mut self, pos: ChunkPos, spawn: SpawnDebug) {
        self.settle(pos);
        let spawned = spawn(pos, self.placing_conditions().difficulty);
        let Some(proto) = self.protos.get_mut(&pos) else {
            return;
        };
        for tag in spawned.tags {
            proto.add_entity(tag);
        }
        self.worldgen_entities.created += spawned.created;
    }
}
