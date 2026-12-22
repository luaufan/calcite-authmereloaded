pub mod builder;
mod buried_treasure;
mod desert_pyramid;
mod end_city;
mod mansion;
mod fortress;
mod fortress_castle;
pub mod frame;
mod igloo;
mod jigsaw;
mod jungle_temple;
mod mineshaft;
mod mobs;
pub mod monument;
mod nether_fossil;
mod ocean_ruin;
mod ruined_portal;
mod scattered;
mod shipwreck;
mod stronghold;
mod stronghold_rooms;
mod swamp_hut;
mod template_piece;
pub mod tuning;

pub use jigsaw::post_process as jigsaw_post_process;
pub use mobs::draw_finalize;
pub use calcite_worldgen::template::{Conditions, Finalize, FinalizeEntity, Site, SpawnedEntity};

use std::sync::OnceLock;

use calcite_data::BlockState;
use calcite_random::PositionalRandomFactory;
use calcite_worldgen::feature::{Region, WorldgenRandom};
use calcite_worldgen::seeding::{AnyRandom, Seeding};
use calcite_worldgen::template::{SettingsRandom, Spawning, Target, TemplateLevel};

use crate::definition::{StructureKind, structures};
use crate::generate::StructureStart;
use crate::geometry::BoundingBox;
use crate::kind::PieceKind;
use crate::piece::Piece;
use crate::references::References;
use builder::Builder;
use frame::Frame;
use tuning::step_index;

const REGION_RANDOM: &str = "minecraft:worldgen_region_random";

pub trait StartStore {
    fn with_start(&mut self, structure: usize, chunk: [i32; 2], place: &mut dyn FnMut(&mut StructureStart));
}

pub struct Placing<'w, L: TemplateLevel> {
    pub level: &'w mut L,
    pub random: &'w mut L::Random,
    pub entities: &'w mut Vec<SpawnedEntity>,
    pub finalize: Finalize,
    pub seed: i64,
    pub chunk_bb: BoundingBox,
    pub reference: [i32; 3],
    pub keep_jigsaws: bool,
}

impl<L: TemplateLevel> Placing<'_, L> {
    pub fn target(&mut self) -> Target<'_, L> {
        let spawning = Spawning { entities: &mut *self.entities, finalize: self.finalize };
        Target { level: &mut *self.level, random: &mut *self.random, settings_random: SettingsRandom::Positional, spawning: Some(spawning) }
    }

    pub fn spawn_mob(&mut self, kind: &'static str, pos: [i32; 3], persistent: bool) {
        let mut spawning = Spawning { entities: &mut *self.entities, finalize: self.finalize };
        mobs::spawn_mob((&mut *self.level, &mut *self.random), &mut spawning, kind, pos, persistent);
    }

    pub fn builder(&mut self, frame: Frame) -> Builder<'_, L> {
        Builder::new(&mut *self.level, &mut *self.random, self.chunk_bb, frame)
    }

    pub fn level_random<T>(&mut self, draw: impl FnOnce(&mut AnyRandom) -> T) -> T {
        self.level.with_level_random(self.random, draw)
    }

    pub fn set_block(&mut self, pos: [i32; 3], state: BlockState, flags: u32) {
        self.level.set_block(self.random, pos, state, flags);
    }

    pub fn set_loot_table(&mut self, pos: [i32; 3], loot_table: &'static str) {
        builder::set_loot_table(self.level, self.random, pos, loot_table);
    }

    pub fn chest_at(&mut self, pos: [i32; 3], loot_table: &'static str, state: BlockState) -> bool {
        builder::create_chest(self.level, self.random, self.chunk_bb, pos, loot_table, Some(state))
    }
}

pub struct ChunkPlacer<'s> {
    references: References,
    starts: &'s mut dyn StartStore,
    seed: i64,
    finalize: Finalize,
    pub entities: Vec<SpawnedEntity>,
}

pub fn is_ported(structure: usize) -> bool {
    matches!(
        structures()[structure].kind,
        StructureKind::Jigsaw(_)
            | StructureKind::BuriedTreasure
            | StructureKind::DesertPyramid
            | StructureKind::JungleTemple
            | StructureKind::Stronghold
            | StructureKind::Fortress
            | StructureKind::Mineshaft { .. }
            | StructureKind::OceanMonument
            | StructureKind::SwampHut
            | StructureKind::Igloo
            | StructureKind::Shipwreck { .. }
            | StructureKind::NetherFossil { .. }
            | StructureKind::OceanRuin { .. }
            | StructureKind::EndCity
            | StructureKind::RuinedPortal { .. }
            | StructureKind::WoodlandMansion
    )
}

pub fn ported_structures() -> impl Iterator<Item = &'static str> {
    (0..structures().len()).filter(|&structure| is_ported(structure)).map(|structure| structures()[structure].name)
}

fn structures_by_step() -> &'static [Vec<usize>] {
    static BY_STEP: OnceLock<Vec<Vec<usize>>> = OnceLock::new();
    BY_STEP.get_or_init(|| {
        let mut by_step = vec![Vec::new(); tuning::placement().steps.len()];
        for (structure, definition) in structures().iter().enumerate() {
            by_step[step_index(definition.step)].push(structure);
        }
        by_step
    })
}

pub fn region_random(seed: i64, legacy_random: bool, [chunk_x, chunk_z]: [i32; 2]) -> AnyRandom {
    Seeding::new(seed, legacy_random).random_factory(REGION_RANDOM).at(chunk_x << 4, 0, chunk_z << 4)
}

pub fn writable_area(region: &Region) -> BoundingBox {
    let [chunk_x, chunk_z] = region.center();
    let [x, z] = [chunk_x << 4, chunk_z << 4];
    let center = &region.chunks()[4];
    BoundingBox::new(x, center.generation_min_y() + 1, z, x + 15, center.generation_max_y(), z + 15)
}

impl<'s> ChunkPlacer<'s> {
    pub fn new(seed: i64, references: References, starts: &'s mut dyn StartStore, finalize: Finalize) -> ChunkPlacer<'s> {
        ChunkPlacer {
            references,
            starts,
            seed,
            finalize,
            entities: Vec::new(),
        }
    }

    pub fn place_step(&mut self, step: usize, region: &mut Region, random: &mut WorldgenRandom, decoration_seed: i64) {
        let Some(structures) = structures_by_step().get(step) else {
            return;
        };
        for (index, &structure) in structures.iter().enumerate() {
            random.set_feature_seed(decoration_seed, index, step);
            if !is_ported(structure) {
                continue;
            }
            let ChunkPlacer { references, starts, seed, entities, finalize } = self;
            for source in references.for_structure(structure) {
                starts.with_start(structure, source, &mut |start| {
                    let chunk_bb = writable_area(region);
                    let mut placing = Placing {
                        level: &mut *region,
                        random: &mut *random,
                        entities: &mut *entities,
                        finalize: finalize.within(structure),
                        seed: *seed,
                        chunk_bb,
                        reference: [0; 3],
                        keep_jigsaws: false,
                    };
                    place_start(start, &mut placing);
                });
            }
        }
    }
}

pub fn place_start<L: TemplateLevel>(start: &mut StructureStart, placing: &mut Placing<L>) {
    let Some(first) = start.pieces.first() else {
        return;
    };
    let [center_x, _, center_z] = first.bb.center();
    placing.reference = [center_x, first.bb.min_y, center_z];
    place_in_chunk(start, placing);
}

fn place_in_chunk<L: TemplateLevel>(start: &mut StructureStart, placing: &mut Placing<L>) {
    let chunk = start.chunk;
    for piece in &mut start.pieces {
        if !piece.bb.intersects(&placing.chunk_bb) {
            continue;
        }
        if piece.kind == PieceKind::OceanMonumentBuilding {
            monument::post_process(piece, chunk, placing);
        } else {
            post_process(piece, placing);
        }
    }
    match structures()[start.structure].kind {
        StructureKind::DesertPyramid => desert_pyramid::after_place(&start.pieces, placing),
        StructureKind::WoodlandMansion => mansion::after_place(&start.pieces, placing),
        _ => {}
    }
}

fn post_process<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    match piece.kind {
        PieceKind::Jigsaw => jigsaw::post_process(piece, placing),
        PieceKind::Igloo => igloo::post_process(piece, placing),
        PieceKind::ShipwreckPiece => shipwreck::post_process(piece, placing),
        PieceKind::NetherFossil => nether_fossil::post_process(piece, placing),
        PieceKind::OceanRuin => ocean_ruin::post_process(piece, placing),
        PieceKind::EndCityPiece => end_city::post_process(piece, placing),
        PieceKind::WoodlandMansionPiece => mansion::post_process(piece, placing),
        PieceKind::RuinedPortal => ruined_portal::post_process(piece, placing),
        PieceKind::BuriedTreasurePiece => buried_treasure::post_process(piece, placing),
        PieceKind::DesertPyramidPiece => desert_pyramid::post_process(piece, placing),
        PieceKind::JunglePyramidPiece => jungle_temple::post_process(piece, placing),
        PieceKind::SwamplandHut => swamp_hut::post_process(piece, placing),
        PieceKind::StrongholdChestCorridor
        | PieceKind::StrongholdFillerCorridor
        | PieceKind::StrongholdFiveCrossing
        | PieceKind::StrongholdLeftTurn
        | PieceKind::StrongholdLibrary
        | PieceKind::StrongholdPortalRoom
        | PieceKind::StrongholdPrisonHall
        | PieceKind::StrongholdRightTurn
        | PieceKind::StrongholdRoomCrossing
        | PieceKind::StrongholdStairsDown
        | PieceKind::StrongholdStart
        | PieceKind::StrongholdStraight
        | PieceKind::StrongholdStraightStairsDown => stronghold::post_process(piece, placing),
        PieceKind::NetherFortressBridgeCrossing
        | PieceKind::NetherFortressBridgeEndFiller
        | PieceKind::NetherFortressBridgeStraight
        | PieceKind::NetherFortressCastleCorridorStairs
        | PieceKind::NetherFortressCastleCorridorTBalcony
        | PieceKind::NetherFortressCastleEntrance
        | PieceKind::NetherFortressCastleSmallCorridorCrossing
        | PieceKind::NetherFortressCastleSmallCorridorLeftTurn
        | PieceKind::NetherFortressCastleSmallCorridor
        | PieceKind::NetherFortressCastleSmallCorridorRightTurn
        | PieceKind::NetherFortressCastleStalkRoom
        | PieceKind::NetherFortressMonsterThrone
        | PieceKind::NetherFortressRoomCrossing
        | PieceKind::NetherFortressStairsRoom
        | PieceKind::NetherFortressStart => fortress::post_process(piece, placing),
        PieceKind::MineShaftCorridor | PieceKind::MineShaftCrossing | PieceKind::MineShaftRoom | PieceKind::MineShaftStairs => {
            mineshaft::post_process(piece, placing);
        }
        _ => {}
    }
}
