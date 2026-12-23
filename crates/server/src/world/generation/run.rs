use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use calcite_world::{Chunk, Section};
use calcite_structures::{References, StructureStart};
use calcite_worldgen::retrogen::{UPGRADE_HEIGHT, UPGRADE_MIN_Y};
use calcite_worldgen::{CachedBiomes, NoiseGrid, ProtoChunk};

use super::noise_source::NoiseSource;
use super::{Generator, OriginalMobs, WorldgenEntities, flat};
use super::worldgen::Worldgen;
use crate::world::chunk_map::{ChunkPos, ChunkStatus, Step};
use crate::world::light::{LightBlocks, LightChange, light_edits, sky_light_sources};
use crate::world::proto::{Draft, Proto};
use crate::world::workers::{Generated, Job, Output, Returned};
use crate::world::{Level, Slot};

pub enum Ran {
    Done,
    Job(Job),
}

impl Level {
    pub fn take_worldgen_entities(&mut self) -> WorldgenEntities {
        std::mem::take(&mut self.worldgen_entities)
    }

    pub(in crate::world) fn run_step(&mut self, index: usize, step: Step, mobs: OriginalMobs) -> Ran {
        let Step { pos, status, loading } = step;
        if loading && status != ChunkStatus::Full {
            self.run_loading_step(pos, status);
            return Ran::Done;
        }
        match status {
            ChunkStatus::Spawn => {
                if !self.protos.get(&pos).is_some_and(|proto| proto.is_upgrading()) {
                    self.spawn_original_mobs(pos, mobs);
                }
                self.set_status(pos, status);
                return Ran::Done;
            }
            ChunkStatus::Empty => {
                let proto = Proto::empty(pos.0, pos.1, self.dimension_type);
                self.protos.insert(pos, Box::new(proto));
                return Ran::Done;
            }
            ChunkStatus::Light => {
                self.settle(pos);
                self.light_step(pos);
                self.set_status(pos, status);
                return Ran::Done;
            }
            ChunkStatus::StructureReferences => {
                let references = self.structures.create_references(pos);
                self.structures.set_references(pos, references);
                self.set_status(pos, status);
                return Ran::Done;
            }
            ChunkStatus::Full => {
                self.settle(pos);
                if let Some(mut proto) = self.protos.remove(&pos) {
                    let entities = proto.take_entities();
                    if !entities.is_empty() {
                        self.worldgen_entities.chunks.push((pos, entities));
                    }
                    self.insert_loaded(pos, Arc::new(proto.into_full()), false);
                    self.mark_unsaved(pos);
                }
                return Ran::Done;
            }
            _ => {}
        }
        let job = match &self.generator {
            Generator::Flat(worldgen) | Generator::Debug(worldgen) if matches!(status, ChunkStatus::NoiseBiomes | ChunkStatus::Terrain) => {
                let worldgen = Arc::clone(worldgen);
                self.settle(pos);
                if let Some(proto) = self.protos.get_mut(&pos) {
                    match (status, worldgen.flat_terrain(), worldgen.fixed_biome()) {
                        (ChunkStatus::NoiseBiomes, _, Some(biome)) => proto.fill_noise_biomes(u32::from(biome)),
                        (ChunkStatus::Terrain, Some(terrain), _) => flat::build_terrain(terrain, proto),
                        _ => {}
                    }
                }
                None
            }
            Generator::Flat(worldgen) | Generator::Noise(worldgen) | Generator::Debug(worldgen) => {
                let worldgen = Arc::clone(worldgen);
                self.worldgen_job(worldgen, index, step)
            }
            Generator::Unsupported => None,
        };
        match job {
            Some(job) => Ran::Job(job),
            None => {
                self.set_status(pos, status);
                Ran::Done
            }
        }
    }

    pub(in crate::world) fn finish_generated(&mut self, Generated { step, output, .. }: Generated) -> bool {
        match output {
            Output::Starts(mut starts) => {
                if self.protos.get(&step.pos).is_some_and(|proto| proto.is_upgrading()) {
                    starts.retain(fits_upgrade);
                    self.structures.merge_starts(step.pos, starts);
                } else {
                    self.structures.set_starts(step.pos, starts);
                }
            }
            Output::Chunks(chunks) => self.take_returned(chunks),
            Output::Decorated(chunks, created, poi_changes) => {
                self.take_returned(chunks);
                self.worldgen_entities.created += created;
                for (pos, old, new) in poi_changes {
                    self.update_poi(pos, old, new);
                }
            }
            Output::Proto(proto, sources, blocks) => {
                self.lent_noise.returned(step.pos);
                self.protos.insert(step.pos, proto);
                self.light_precomputed(step.pos, *sources, blocks);
            }
            Output::Abandoned(chunks, _) => {
                self.take_returned(chunks);
                return false;
            }
        }
        self.set_status(step.pos, step.status);
        true
    }

    fn take_returned(&mut self, chunks: Vec<(ChunkPos, Returned)>) {
        for (pos, returned) in chunks {
            self.lent_noise.returned(pos);
            match returned {
                Returned::Draft(mut draft) => {
                    draft.proto.unsaved = true;
                    self.drafts.insert(pos, draft);
                }
                Returned::Settled(mut proto, changed) => {
                    proto.unsaved = true;
                    self.protos.insert(pos, proto);
                    match changed {
                        Some(LightChange { edits, sources, blocks }) => self.light_returned(pos, edits, *sources, blocks),
                        None => self.light_untouched(pos),
                    }
                }
            }
        }
    }

    fn run_loading_step(&mut self, pos: ChunkPos, status: ChunkStatus) {
        match status {
            ChunkStatus::Features => self.drop_noise_biomes(pos),
            ChunkStatus::InitializeLight => {
                self.settle(pos);
                self.light_blocks_settled(pos);
            }
            ChunkStatus::Light => {
                self.settle(pos);
                self.light_step(pos);
            }
            _ => {}
        }
    }

    fn worldgen_job(&mut self, noise: Arc<Worldgen>, level: usize, step: Step) -> Option<Job> {
        let Step { pos, status, .. } = step;
        match status {
            ChunkStatus::StructureStarts if noise.generates_structures() => {
                let existing: Vec<usize> = self.structures.valid_references(pos).into_iter().map(|(structure, _)| structure).collect();
                Some(Box::new(move || {
                    let starts = noise.create_structures(level, [pos.0, pos.1], &existing);
                    Generated { level, step, output: Output::Starts(starts) }
                }))
            }
            ChunkStatus::NoiseBiomes => {
                let blender = self.blender(pos);
                let source = self.take_source(pos)?;
                Some(Box::new(move || {
                    let mut draft = source.into_draft();
                    noise.create_noise_biomes(level, &mut draft.raw, blender.as_deref());
                    Generated { level, step, output: Output::Chunks(vec![(pos, Returned::Draft(Box::new(draft)))]) }
                }))
            }
            ChunkStatus::Biomes => {
                let grid = self.noise_grid(pos);
                let source = self.take_source(pos)?;
                Some(Box::new(move || {
                    let mut draft = source.into_draft();
                    let cached = CachedBiomes::new(grid, noise.zoom_seed());
                    draft.raw.fill_biomes(|min, _| cached.fill_section(min));
                    draft.raw.set_status(calcite_worldgen::ChunkStatus::Biomes);
                    Generated { level, step, output: Output::Chunks(vec![(pos, Returned::Draft(Box::new(draft)))]) }
                }))
            }
            ChunkStatus::Terrain => {
                let blender = self.blender(pos);
                let source = self.take_source(pos)?;
                let starts = self.structures.referenced(pos);
                let references = self.structures.references(pos).cloned().unwrap_or_default();
                Some(Box::new(move || {
                    let mut draft = source.into_draft();
                    let beardifier = starts.beardifier(pos, &references);
                    noise.build_terrain(level, (&beardifier, blender.as_deref()), &mut draft.raw);
                    Generated { level, step, output: Output::Chunks(vec![(pos, Returned::Draft(Box::new(draft)))]) }
                }))
            }
            ChunkStatus::Features => {
                self.drop_noise_biomes(pos);
                if noise.decorates_nothing() && self.structures.references(pos).is_none_or(References::is_empty) {
                    return None;
                }
                noise.begin_decorating();
                let taken: Vec<(ChunkPos, Source, bool)> = neighbours(pos)
                    .into_iter()
                    .filter_map(|other| self.region_source(other).map(|(source, kept)| (other, source, kept)))
                    .collect();
                if taken.len() != 9 {
                    for (other, source, kept) in taken {
                        self.lent_noise.returned(other);
                        match (source, kept) {
                            (_, false) => {}
                            (Source::Proto(proto), true) => {
                                self.protos.insert(other, proto);
                            }
                            (Source::Draft(draft), true) => {
                                self.drafts.insert(other, draft);
                            }
                        }
                    }
                    return None;
                }
                let mut starts = self.structures.referenced(pos);
                let references = self.structures.references(pos).cloned().unwrap_or_default();
                let light = self.region_light(pos);
                let conditions = self.placing_conditions();
                Some(Box::new(move || {
                    let (mut meta, mut raws): (Vec<(ChunkPos, Proto, bool)>, Vec<ProtoChunk>) = taken
                        .into_iter()
                        .map(|(other, source, kept)| {
                            let draft = source.into_draft();
                            ((other, draft.proto, kept), draft.raw)
                        })
                        .unzip();
                    let decorated = catch_unwind(AssertUnwindSafe(|| noise.decorate(level, &mut raws, (references, &light), &mut starts, conditions)));
                    let spawned = match decorated {
                        Ok(spawned) => spawned,
                        Err(panic) => {
                            let chunks = kept_chunks(meta, raws);
                            return Generated { level, step, output: Output::Abandoned(chunks, Some(panic)) };
                        }
                    };
                    let featured: Vec<([f64; 3], _)> = raws.iter_mut().flat_map(ProtoChunk::take_entities).map(|entity| (entity.position, entity.tag())).collect();
                    let poi_changes = raws.iter_mut().flat_map(ProtoChunk::take_poi_changes).collect();
                    let mut created = 0;
                    for (position, tag) in spawned.into_iter().map(|entity| (entity.position, entity.tag)).chain(featured) {
                        created += crate::game::entities::ids_taken(&tag);
                        let chunk = entity_chunk(position);
                        if let Some((_, proto, true)) = meta.iter_mut().find(|(other, _, _)| *other == chunk) {
                            proto.add_entity(tag);
                        }
                    }
                    let chunks = kept_chunks(meta, raws);
                    Generated { level, step, output: Output::Decorated(chunks, created, poi_changes) }
                }))
            }
            ChunkStatus::InitializeLight => {
                let draft = self.drafts.remove(&pos)?;
                Some(Box::new(move || {
                    let proto = draft.into_proto();
                    let sources = sky_light_sources(&proto.chunk);
                    let blocks = LightBlocks::from_chunk(&proto.chunk);
                    Generated { level, step, output: Output::Proto(Box::new(proto), Box::new(sources), blocks) }
                }))
            }
            _ => None,
        }
    }

    fn noise_grid(&self, pos: ChunkPos) -> NoiseGrid {
        let sources: [NoiseSource; 9] = std::array::from_fn(|slot| {
            let other = neighbour(pos, slot);
            if let Some(lent) = self.lent_noise.source(other) {
                return lent;
            }
            if let Some(draft) = self.drafts.get(&other) {
                return match draft.raw.noise_biomes() {
                    Some(grid) => NoiseSource::Grid(grid),
                    None => NoiseSource::Raw(&draft.raw),
                };
            }
            if let Some(proto) = self.protos.get(&other) {
                return match proto.noise_biomes() {
                    Some(sections) => NoiseSource::Sections(sections, proto.chunk.min_y),
                    None => NoiseSource::Chunk(&proto.chunk),
                };
            }
            match self.chunks.get(&other) {
                Some(Slot { chunk, .. }) => NoiseSource::Chunk(chunk),
                None => panic!("the biomes step runs only once every neighbour has noise biomes"),
            }
        });
        let section_count = self.dimension_type.section_count();
        NoiseGrid::gather([pos.0, pos.1], self.min_y() >> 4, section_count, |quart| {
            let [x, _, z] = quart;
            let slot = ((z >> 2) - pos.1 + 1) * 3 + (x >> 2) - pos.0 + 1;
            sources[slot as usize].noise_biome(quart)
        })
    }

    fn drop_noise_biomes(&mut self, pos: ChunkPos) {
        if let Some(draft) = self.drafts.get_mut(&pos) {
            draft.raw.set_noise_biomes(None);
        } else if let Some(proto) = self.protos.get_mut(&pos) {
            proto.drop_noise_biomes();
        }
    }

    pub(in crate::world) fn persisted_status(&self, pos: ChunkPos) -> Option<ChunkStatus> {
        self.drafts.get(&pos).map(|draft| draft.proto.status).or_else(|| self.protos.get(&pos).map(|proto| proto.status))
    }

    fn take_source(&mut self, pos: ChunkPos) -> Option<Source> {
        if let Some(draft) = self.drafts.remove(&pos) {
            self.lent_noise.lend_draft(pos, &draft, self.min_y(), self.dimension_type.section_count());
            return Some(Source::Draft(draft));
        }
        let proto = self.protos.remove(&pos)?;
        self.lent_noise.lend_proto(pos, &proto);
        Some(Source::Proto(proto))
    }

    fn region_source(&mut self, pos: ChunkPos) -> Option<(Source, bool)> {
        if let Some(draft) = self.drafts.remove(&pos) {
            self.lent_noise.lend_draft(pos, &draft, self.min_y(), self.dimension_type.section_count());
            return Some((Source::Draft(draft), true));
        }
        if let Some(proto) = self.protos.remove(&pos) {
            self.lent_noise.lend_proto(pos, &proto);
            return Some((Source::Proto(proto), true));
        }
        let Slot { chunk, .. } = self.chunks.get(&pos)?;
        Some((Source::Proto(Box::new(Proto::from_full(Chunk::clone(chunk)))), false))
    }

    pub(in crate::world) fn settle(&mut self, pos: ChunkPos) {
        if let Some(draft) = self.drafts.remove(&pos) {
            self.protos.insert(pos, Box::new(draft.into_proto()));
        }
    }

    fn set_status(&mut self, pos: ChunkPos, status: ChunkStatus) {
        if status == ChunkStatus::StructureStarts {
            self.structures_available(pos);
        }
        if let Some(draft) = self.drafts.get_mut(&pos) {
            draft.proto.set_status(status);
        } else if let Some(proto) = self.protos.get_mut(&pos) {
            proto.set_status(status);
        }
    }
}

#[cfg(test)]
mod lending;

enum Source {
    Draft(Box<Draft>),
    Proto(Box<Proto>),
}

impl Source {
    fn into_draft(self) -> Draft {
        match self {
            Source::Draft(draft) => *draft,
            Source::Proto(proto) => Draft::new(*proto),
        }
    }
}

fn returned(draft: Draft) -> Returned {
    if draft.proto.status < ChunkStatus::InitializeLight {
        return Returned::Draft(Box::new(draft));
    }
    let before: Vec<(usize, Section)> = (0..draft.raw.section_count())
        .filter(|&index| draft.raw.section(index).written())
        .map(|index| (index, draft.proto.chunk.sections[index].clone()))
        .collect();
    let proto = draft.into_proto();
    let changed = (!before.is_empty()).then(|| LightChange {
        edits: light_edits(&before, &proto.chunk),
        sources: Box::new(sky_light_sources(&proto.chunk)),
        blocks: LightBlocks::from_chunk(&proto.chunk),
    });
    Returned::Settled(Box::new(proto), changed)
}

fn kept_chunks(meta: Vec<(ChunkPos, Proto, bool)>, raws: Vec<ProtoChunk>) -> Vec<(ChunkPos, Returned)> {
    meta.into_iter()
        .zip(raws)
        .filter(|((_, _, kept), _)| *kept)
        .map(|((other, proto, _), raw)| (other, returned(Draft { proto, raw })))
        .collect()
}

fn fits_upgrade(start: &StructureStart) -> bool {
    let bounds = start.bounding_box();
    !start.is_valid() || (bounds.min_y >= UPGRADE_MIN_Y && bounds.max_y < UPGRADE_MIN_Y + UPGRADE_HEIGHT)
}

fn entity_chunk([x, _, z]: [f64; 3]) -> ChunkPos {
    ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4)
}

fn neighbours(pos: ChunkPos) -> [ChunkPos; 9] {
    std::array::from_fn(|slot| neighbour(pos, slot))
}

fn neighbour((x, z): ChunkPos, slot: usize) -> ChunkPos {
    (x + slot as i32 % 3 - 1, z + slot as i32 / 3 - 1)
}
