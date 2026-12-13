use std::cmp::max;
use std::collections::BTreeMap;

use super::rules::Requirement;

const CHUNK_STATUSES: &str = "minecraft:chunk_status";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ChunkStatus {
    Empty,
    StructureStarts,
    StructureReferences,
    NoiseBiomes,
    Biomes,
    Terrain,
    Features,
    InitializeLight,
    Light,
    Spawn,
    Full,
}

impl ChunkStatus {
    pub const ALL: [ChunkStatus; 11] = [
        ChunkStatus::Empty,
        ChunkStatus::StructureStarts,
        ChunkStatus::StructureReferences,
        ChunkStatus::NoiseBiomes,
        ChunkStatus::Biomes,
        ChunkStatus::Terrain,
        ChunkStatus::Features,
        ChunkStatus::InitializeLight,
        ChunkStatus::Light,
        ChunkStatus::Spawn,
        ChunkStatus::Full,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        calcite_data::registry(CHUNK_STATUSES)
            .and_then(|registry| registry.name_of(self.index()))
            .expect("the chunk status registry is checked at startup")
    }

    pub fn named(name: &str) -> Option<ChunkStatus> {
        let id = calcite_data::registry(CHUNK_STATUSES)?.id_of(name)?;
        ChunkStatus::ALL.get(id).copied()
    }

    pub fn read(text: &str) -> Option<ChunkStatus> {
        ChunkStatus::named(&calcite_data::identifier::parse(text)?)
    }

    pub fn next(self) -> Option<ChunkStatus> {
        ChunkStatus::ALL.get(self.index() + 1).copied()
    }

    pub fn check_registry() -> Result<(), String> {
        let registry = calcite_data::registry(CHUNK_STATUSES).ok_or("there is no chunk status registry")?;
        if registry.entries.len() != ChunkStatus::ALL.len() {
            return Err(format!("vanilla has {} chunk statuses, we know {}", registry.entries.len(), ChunkStatus::ALL.len()));
        }
        Ok(())
    }
}

pub struct Dependencies(Vec<ChunkStatus>);

impl Dependencies {
    pub fn radius(&self) -> i32 {
        self.0.len().saturating_sub(1) as i32
    }

    pub fn radius_of(&self, status: ChunkStatus) -> i32 {
        self.0.iter().rposition(|&needed| needed >= status).map_or(0, |radius| radius as i32)
    }

    pub fn at(&self, distance: i32) -> Option<ChunkStatus> {
        usize::try_from(distance).ok().and_then(|distance| self.0.get(distance)).copied()
    }
}

pub struct Step {
    pub target: ChunkStatus,
    pub direct: Dependencies,
    pub accumulated: Dependencies,
    pub write_radius: i32,
}

pub struct Pyramid(Vec<Step>);

impl Pyramid {
    pub fn build(requirements: &BTreeMap<ChunkStatus, Vec<Requirement>>, write_radii: &BTreeMap<ChunkStatus, u8>) -> Pyramid {
        let mut steps: Vec<Step> = Vec::with_capacity(ChunkStatus::ALL.len());
        for status in ChunkStatus::ALL {
            let mut direct = match steps.last() {
                Some(parent) => vec![parent.target],
                None => Vec::new(),
            };
            for requirement in requirements.get(&status).into_iter().flatten() {
                let length = requirement.radius as usize + 1;
                if direct.len() < length {
                    direct.resize(length, requirement.status);
                }
                for needed in &mut direct[..length] {
                    *needed = max(*needed, requirement.status);
                }
            }
            let accumulated = match steps.last() {
                Some(parent) => accumulate(&direct, parent),
                None => direct.clone(),
            };
            steps.push(Step {
                target: status,
                direct: Dependencies(direct),
                accumulated: Dependencies(accumulated),
                write_radius: write_radii.get(&status).map_or(0, |&radius| i32::from(radius)),
            });
        }
        Pyramid(steps)
    }

    pub fn step_to(&self, status: ChunkStatus) -> &Step {
        &self.0[status.index()]
    }
}

fn accumulate(direct: &[ChunkStatus], parent: &Step) -> Vec<ChunkStatus> {
    let parent_radius = direct.iter().rposition(|&needed| needed >= parent.target).unwrap_or(0);
    let inherited = &parent.accumulated.0;
    let length = max(parent_radius + inherited.len(), direct.len());
    (0..length)
        .map(|distance| {
            let from_parent = distance
                .checked_sub(parent_radius)
                .and_then(|inner| inherited.get(inner))
                .copied();
            match (direct.get(distance).copied(), from_parent) {
                (Some(own), Some(inherited)) => max(own, inherited),
                (Some(own), None) => own,
                (None, Some(inherited)) => inherited,
                (None, None) => unreachable!("the accumulated range covers both lists"),
            }
        })
        .collect()
}
