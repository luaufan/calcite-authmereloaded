use calcite_world::{Chunk, Container};
use calcite_worldgen::{Biome, ChunkBiomes, ProtoChunk};

use crate::world::chunk_map::{ChunkPos, ChunkStatus};
use crate::world::pos_hash::PosMap;
use crate::world::proto::{Draft, Proto};

pub enum NoiseSource<'a> {
    Grid(&'a ChunkBiomes),
    Raw(&'a ProtoChunk),
    Sections(&'a [Container], i32),
    Chunk(&'a Chunk),
    Sampled(&'a Sampled),
}

impl NoiseSource<'_> {
    pub fn noise_biome(&self, [x, y, z]: [i32; 3]) -> Biome {
        match self {
            NoiseSource::Grid(grid) => grid.noise_biome([x, y, z]),
            NoiseSource::Raw(raw) => raw.biome(x << 2, y << 2, z << 2),
            NoiseSource::Sections(sections, min_y) => {
                let quart_y = (y - (min_y >> 2)).clamp(0, sections.len() as i32 * 4 - 1);
                let slot = ((quart_y & 3) << 4) | ((z & 3) << 2) | (x & 3);
                sections[(quart_y >> 2) as usize].get(slot as usize) as Biome
            }
            NoiseSource::Chunk(chunk) => chunk.biome([x << 2, y << 2, z << 2]) as Biome,
            NoiseSource::Sampled(sampled) => sampled.noise_biome([x, y, z]),
        }
    }
}

enum Lent {
    Grid(ChunkBiomes),
    Sections(Vec<Container>, i32),
    Sampled(Sampled),
}

pub struct Sampled {
    min_quart_y: i32,
    layers: i32,
    biomes: Vec<Biome>,
}

impl Sampled {
    fn of(source: &NoiseSource<'_>, (x, z): ChunkPos, min_y: i32, section_count: usize) -> Sampled {
        let min_quart_y = min_y >> 2;
        let layers = section_count as i32 * 4;
        let biomes = (0..layers)
            .flat_map(|y| (0..16).map(move |column| [(x << 2) + (column & 3), min_quart_y + y, (z << 2) + (column >> 2)]))
            .map(|quart| source.noise_biome(quart))
            .collect();
        Sampled { min_quart_y, layers, biomes }
    }

    fn noise_biome(&self, [x, y, z]: [i32; 3]) -> Biome {
        let layer = (y - self.min_quart_y).clamp(0, self.layers - 1);
        self.biomes[(layer * 16 + ((z & 3) << 2) + (x & 3)) as usize]
    }
}

#[derive(Default)]
pub struct LentNoise(PosMap<ChunkPos, Lent>);

impl LentNoise {
    pub fn lend_draft(&mut self, pos: ChunkPos, draft: &Draft, min_y: i32, section_count: usize) {
        if draft.proto.status < ChunkStatus::NoiseBiomes {
            return;
        }
        let lent = match draft.raw.noise_biomes() {
            Some(grid) => Lent::Grid(grid.clone()),
            None => Lent::Sampled(Sampled::of(&NoiseSource::Raw(&draft.raw), pos, min_y, section_count)),
        };
        self.0.insert(pos, lent);
    }

    pub fn lend_proto(&mut self, pos: ChunkPos, proto: &Proto) {
        if proto.status < ChunkStatus::NoiseBiomes {
            return;
        }
        let lent = match proto.noise_biomes() {
            Some(sections) => Lent::Sections(sections.to_vec(), proto.chunk.min_y),
            None => Lent::Sections(proto.chunk.sections.iter().map(|section| section.biomes.clone()).collect(), proto.chunk.min_y),
        };
        self.0.insert(pos, lent);
    }

    pub fn returned(&mut self, pos: ChunkPos) {
        self.0.remove(&pos);
    }

    pub fn source(&self, pos: ChunkPos) -> Option<NoiseSource<'_>> {
        self.0.get(&pos).map(|lent| match lent {
            Lent::Grid(grid) => NoiseSource::Grid(grid),
            Lent::Sections(sections, min_y) => NoiseSource::Sections(sections, *min_y),
            Lent::Sampled(sampled) => NoiseSource::Sampled(sampled),
        })
    }
}
