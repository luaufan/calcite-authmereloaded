use std::collections::HashSet;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::biome_manager::BiomeMask;
use calcite_worldgen::{LastResult, SamplerContext};

use crate::context::{Dimension, set_mask};
use crate::definition::{PlacementKind, structure_sets, structures};
use crate::geometry::java_round;

const RING_SEARCH_RADIUS: i32 = 112;

pub struct StructureState {
    seed: i64,
    origin: [i32; 2],
    possible_sets: Vec<usize>,
    placements: Vec<Vec<usize>>,
    rings: Vec<Option<Rings>>,
}

pub struct Rings {
    pub positions: Vec<[i32; 2]>,
    lookup: HashSet<[i32; 2]>,
}

impl StructureState {
    pub fn new(dimension: &Dimension, seed: i64) -> StructureState {
        StructureState::build(dimension, seed, seed, (0..structure_sets().len()).collect())
    }

    pub fn flat(dimension: &Dimension, seed: i64, overrides: Option<&[usize]>) -> StructureState {
        let sets = overrides.map_or_else(|| (0..structure_sets().len()).collect(), <[usize]>::to_vec);
        StructureState::build(dimension, seed, 0, sets)
    }

    fn build(dimension: &Dimension, seed: i64, ring_seed: i64, sets: Vec<usize>) -> StructureState {
        let possible = dimension.possible_biome_mask();
        let possible_sets: Vec<usize> = sets
            .into_iter()
            .filter(|&set| {
                structure_sets()[set]
                    .entries
                    .iter()
                    .any(|entry| set_mask(&structures()[usize::from(entry.structure)].biomes).intersects(&possible))
            })
            .collect();
        let mut placements: Vec<Vec<usize>> = vec![Vec::new(); structures().len()];
        for &set in &possible_sets {
            for entry in structure_sets()[set].entries {
                let structure = usize::from(entry.structure);
                if set_mask(&structures()[structure].biomes).intersects(&possible) {
                    placements[structure].push(set);
                }
            }
        }
        let mut rings: Vec<Option<Rings>> = (0..structure_sets().len()).map(|_| None).collect();
        for &set in &possible_sets {
            if let PlacementKind::ConcentricRings { distance, spread, count, ref preferred_biomes } = structure_sets()[set].placement.kind {
                let positions = ring_positions(dimension, ring_seed, [distance, spread, count], &set_mask(preferred_biomes));
                let lookup = positions.iter().copied().collect();
                rings[set] = Some(Rings { positions, lookup });
            }
        }
        let uses_origin = possible_sets.iter().any(|&set| matches!(structure_sets()[set].placement.kind, PlacementKind::DimensionOrigin));
        let origin = if uses_origin { dimension.origin() } else { [0, 0] };
        StructureState { seed, origin, possible_sets, placements, rings }
    }

    pub fn origin(&self) -> [i32; 2] {
        self.origin
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn possible_sets(&self) -> &[usize] {
        &self.possible_sets
    }

    pub fn placements_for(&self, structure: usize) -> &[usize] {
        &self.placements[structure]
    }

    pub fn rings(&self, set: usize) -> Option<&Rings> {
        self.rings[set].as_ref()
    }

    pub fn is_ring_chunk(&self, set: usize, x: i32, z: i32) -> bool {
        self.rings[set].as_ref().is_some_and(|rings| rings.lookup.contains(&[x, z]))
    }
}

fn ring_positions(dimension: &Dimension, seed: i64, [distance, spread, count]: [i32; 3], preferred: &BiomeMask) -> Vec<[i32; 2]> {
    let mut searches = Vec::with_capacity(count as usize);
    if count == 0 {
        return Vec::new();
    }
    let mut random = LegacyRandom::new(seed);
    let mut angle = random.next_double() * PI * 2.0;
    let mut position_in_circle = 0;
    let mut circle = 0;
    let mut spread = spread;
    for index in 0..count {
        let base = 4 * distance + distance * circle * 6;
        let dist = f64::from(base) + (random.next_double() - 0.5) * (f64::from(distance) * 2.5);
        let initial_x = java_round(calcite_math::cos(angle) * dist) as i32;
        let initial_z = java_round(calcite_math::sin(angle) * dist) as i32;
        searches.push(RingSearch { initial: [initial_x, initial_z], random: random.fork() });
        angle += PI * 2.0 / f64::from(spread);
        position_in_circle += 1;
        if position_in_circle == spread {
            circle += 1;
            position_in_circle = 0;
            spread += 2 * spread / (circle + 1);
            spread = spread.min(count - index);
            angle += random.next_double() * PI * 2.0;
        }
    }
    let threads = if dimension.fixed_biome().is_some() { 1 } else { thread::available_parallelism().map_or(1, usize::from).min(searches.len()) };
    if threads == 1 {
        let mut ctx = SamplerContext::cached();
        return searches.iter().map(|search| search.run(dimension, preferred, &mut ctx)).collect();
    }
    let next = AtomicUsize::new(0);
    let mut positions = vec![[0, 0]; searches.len()];
    let found: Vec<Vec<(usize, [i32; 2])>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut ctx = SamplerContext::cached();
                    let mut found = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(search) = searches.get(index) else {
                            return found;
                        };
                        found.push((index, search.run(dimension, preferred, &mut ctx)));
                    }
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().expect("a ring search doesn't panic")).collect()
    });
    for (index, position) in found.into_iter().flatten() {
        positions[index] = position;
    }
    positions
}

struct RingSearch {
    initial: [i32; 2],
    random: LegacyRandom,
}

impl RingSearch {
    fn run(&self, dimension: &Dimension, preferred: &BiomeMask, ctx: &mut SamplerContext) -> [i32; 2] {
        let [x, z] = self.initial;
        let mut random = self.random.clone();
        let found = find_biome_horizontal(dimension, [(x << 4) + 8, (z << 4) + 8], preferred, &mut random, ctx);
        found.map_or(self.initial, |[x, z]| [x >> 4, z >> 4])
    }
}

fn find_biome_horizontal(
    dimension: &Dimension,
    [x, z]: [i32; 2],
    allowed: &BiomeMask,
    random: &mut LegacyRandom,
    ctx: &mut SamplerContext,
) -> Option<[i32; 2]> {
    if let Some(biome) = dimension.fixed_biome() {
        if !allowed.has(biome) {
            return None;
        }
        let found_x = x - RING_SEARCH_RADIUS + random.next_int_bounded(RING_SEARCH_RADIUS * 2 + 1);
        let found_z = z - RING_SEARCH_RADIUS + random.next_int_bounded(RING_SEARCH_RADIUS * 2 + 1);
        return Some([found_x, found_z]);
    }
    let center_x = x >> 2;
    let center_z = z >> 2;
    let radius = RING_SEARCH_RADIUS >> 2;
    let side = radius * 2 + 1;
    let mut last = LastResult::default();
    let mut result = None;
    let mut found = 0;
    dimension.visit_biomes_y0(ctx, [center_x - radius, center_z - radius], [side, side], &mut last, |qx, qz, biome| {
        if allowed.has(biome) {
            if result.is_none() || random.next_int_bounded(found + 1) == 0 {
                result = Some([qx << 2, qz << 2]);
            }
            found += 1;
        }
    });
    result
}
