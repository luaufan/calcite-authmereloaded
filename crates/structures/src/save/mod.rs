mod element;
mod legacy;
mod names;
mod template;

use calcite_data::{Direction, identifier};
use calcite_nbt::{Compound, Tag};
use calcite_random::LegacyRandom;

use crate::definition::{structure_index, structures};
use crate::generate::StructureStart;
use crate::geometry::{BoundingBox, data_2d, from_2d, random_horizontal};
use crate::jigsaw::elements::{bounding_box, has_bounding_box};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::legacy::monument::building_box;
use crate::piece::{Piece, PieceData};
use crate::random::set_large_feature_seed;
use crate::references::{References, chunk_from_key, chunk_key};
use template::{load_jigsaw, load_template, save_jigsaw, save_template};

const MAX_REFERENCE_DISTANCE: i32 = 8;

pub enum Problem {
    Error(String),
    Warning(String),
}

#[derive(Default)]
pub struct Writer(pub Compound);

impl Writer {
    pub fn put(&mut self, key: &str, value: Tag) {
        self.0.insert(key.to_owned(), value);
    }

    pub fn int(&mut self, key: &str, value: i32) {
        self.put(key, Tag::Int(value));
    }

    pub fn boolean(&mut self, key: &str, value: bool) {
        self.put(key, Tag::Byte(i8::from(value)));
    }

    pub fn string(&mut self, key: &str, value: &str) {
        self.put(key, Tag::String(value.to_owned()));
    }
}

pub fn write_box(bb: &BoundingBox) -> Tag {
    Tag::IntArray(vec![bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z])
}

pub fn read_box(tag: &Tag) -> Option<BoundingBox> {
    let values: Vec<i32> = match tag {
        Tag::IntArray(values) => values.clone(),
        Tag::List(values) => values.iter().map(Tag::int_value).collect::<Option<_>>()?,
        _ => return None,
    };
    let [min_x, min_y, min_z, max_x, max_y, max_z] = values.try_into().ok()?;
    Some(BoundingBox::new(min_x, min_y, min_z, max_x, max_y, max_z))
}

pub fn save_piece(piece: &Piece) -> Compound {
    let mut tag = Writer::default();
    tag.string("id", piece.kind.id());
    tag.put("BB", write_box(&piece.bb));
    tag.int("O", piece.orientation.map_or(-1, data_2d));
    tag.int("GD", piece.gen_depth);
    match &piece.data {
        PieceData::Plain => {}
        PieceData::Template(template) => save_template(piece.kind, template, &mut tag),
        PieceData::Jigsaw(jigsaw) => save_jigsaw(jigsaw, &mut tag),
        PieceData::Legacy(data) => legacy::save(piece.kind, data, &mut tag),
    }
    tag.0
}

fn load_reported_piece(tag: &Compound, problems: &mut Vec<Problem>) -> Option<Piece> {
    let id = tag.string("id").unwrap_or_default();
    let Some(kind) = PieceKind::from_id(id) else {
        problems.push(Problem::Error(format!("Unknown structure piece id: {}", piece_id(id))));
        return None;
    };
    let piece = load_piece(tag, kind, problems);
    if piece.is_none() {
        problems.push(Problem::Error(format!("Exception loading structure piece with id {}", kind.id())));
    }
    piece
}

fn piece_id(id: &str) -> String {
    let id = id.to_lowercase();
    if id.contains(':') { id } else { format!("minecraft:{id}") }
}

fn load_piece(tag: &Compound, kind: PieceKind, problems: &mut Vec<Problem>) -> Option<Piece> {
    let gen_depth = tag.int("GD").unwrap_or(0);
    let bb = read_box(tag.get("BB")?)?;
    let orientation = match tag.int("O").unwrap_or(0) {
        -1 => None,
        value => Some(from_2d(value)),
    };
    let piece = match kind {
        PieceKind::Jigsaw => {
            let jigsaw = load_jigsaw(tag, problems).filter(|jigsaw| has_bounding_box(jigsaw.element))?;
            Piece {
                kind,
                bb: bounding_box(jigsaw.element, jigsaw.position, jigsaw.rotation),
                orientation,
                gen_depth,
                data: PieceData::Jigsaw(Box::new(jigsaw)),
            }
        }
        PieceKind::Igloo
        | PieceKind::ShipwreckPiece
        | PieceKind::NetherFossil
        | PieceKind::OceanRuin
        | PieceKind::RuinedPortal
        | PieceKind::EndCityPiece
        | PieceKind::WoodlandMansionPiece => Piece::template(kind, gen_depth, load_template(kind, tag)?),
        PieceKind::BuriedTreasurePiece => Piece { kind, bb, orientation, gen_depth, data: PieceData::Plain },
        _ => Piece { kind, bb, orientation, gen_depth, data: PieceData::Legacy(legacy::load(kind, tag)?) },
    };
    Some(piece)
}

fn regenerated_monument(pieces: Vec<Piece>, seed: i64, chunk: [i32; 2]) -> Vec<Piece> {
    let Some(old) = pieces.first() else {
        return pieces;
    };
    let mut random = LegacyRandom::new(0);
    set_large_feature_seed(&mut random, seed, chunk);
    let fallback = random_horizontal(&mut random);
    let orientation: Direction = old.orientation.unwrap_or(fallback);
    let bb = building_box(old.bb.min_x, old.bb.min_z, orientation);
    vec![Piece::oriented(PieceKind::OceanMonumentBuilding, 0, bb, orientation, LegacyData::None)]
}

impl StructureStart {
    pub fn save(&self, chunk: [i32; 2]) -> Compound {
        let mut tag = Writer::default();
        tag.int("ChunkX", chunk[0]);
        tag.int("ChunkZ", chunk[1]);
        tag.int("references", self.references);
        tag.put("Children", Tag::List(self.pieces.iter().map(|piece| Tag::Compound(save_piece(piece))).collect()));
        tag.0
    }

    pub fn load(structure: usize, tag: &Compound, seed: i64, problems: &mut Vec<Problem>) -> Option<StructureStart> {
        let chunk = [tag.int("ChunkX").unwrap_or(0), tag.int("ChunkZ").unwrap_or(0)];
        let references = tag.int("references").unwrap_or(0);
        let mut pieces: Vec<Piece> = tag
            .list("Children")
            .unwrap_or_default()
            .iter()
            .filter_map(|child| match child {
                Tag::Compound(child) => load_reported_piece(child, problems),
                _ => None,
            })
            .collect();
        if pieces.is_empty() {
            let class = structures()[structure].kind.java_class();
            let identity = (structure as u32).wrapping_mul(0x9E37_79B1) >> 1;
            problems.push(Problem::Error(format!("Structure net.minecraft.world.level.levelgen.structure.structures.{class}@{identity:x} had no pieces")));
            return None;
        }
        if matches!(structures()[structure].kind, crate::definition::StructureKind::OceanMonument) {
            pieces = regenerated_monument(pieces, seed, chunk);
        }
        Some(StructureStart::new(structure, chunk, references, pieces))
    }
}

pub fn save_structures<'s>(chunk: [i32; 2], starts: impl IntoIterator<Item = &'s StructureStart>, references: &References) -> Compound {
    let mut saved_starts = Compound::new();
    for start in starts {
        saved_starts.insert(structures()[start.structure].name.to_owned(), Tag::Compound(start.save(chunk)));
    }
    let mut saved_references = Compound::new();
    for (structure, sources) in references.structures() {
        let sources: Vec<i64> = sources.map(chunk_key).collect();
        if !sources.is_empty() {
            saved_references.insert(structures()[structure].name.to_owned(), Tag::LongArray(sources));
        }
    }
    let mut tag = Compound::new();
    tag.insert("starts".to_owned(), Tag::Compound(saved_starts));
    tag.insert("References".to_owned(), Tag::Compound(saved_references));
    tag
}

pub fn load_structures(tag: &Compound, chunk: [i32; 2], seed: i64, problems: &mut Vec<Problem>) -> (Vec<StructureStart>, References) {
    let mut starts = Vec::new();
    let saved_starts = tag.compound("starts").map(Compound::iter_java_order).into_iter().flatten();
    for (key, start) in saved_starts {
        let id = identifier::parse(key);
        let Some(structure) = id.as_deref().and_then(structure_index) else {
            problems.push(Problem::Error(format!("Unknown structure start: {}", id.as_deref().unwrap_or("null"))));
            continue;
        };
        let start = match start {
            Tag::Compound(start) => StructureStart::load(structure, start, seed, problems),
            _ => None,
        };
        starts.extend(start);
    }
    starts.sort_by_key(|start| start.structure);
    let mut references = References::default();
    if let Some(saved) = tag.compound("References") {
        for (key, sources) in saved.iter_java_order() {
            let Some(id) = identifier::parse(key) else {
                problems.push(Problem::Warning(format!("Found reference to a structure with invalid id '{key}' in chunk [{}, {}], discarding", chunk[0], chunk[1])));
                continue;
            };
            let Some(structure) = structure_index(&id) else {
                problems.push(Problem::Warning(format!("Found reference to an unknown structure '{id}' in chunk [{}, {}], discarding", chunk[0], chunk[1])));
                continue;
            };
            let Tag::LongArray(sources) = sources else {
                continue;
            };
            let name = structures()[structure].name;
            let kept: Vec<[i32; 2]> = sources
                .iter()
                .map(|&key| chunk_from_key(key))
                .filter(|source| {
                    let near = (source[0] - chunk[0]).abs().max((source[1] - chunk[1]).abs()) <= MAX_REFERENCE_DISTANCE;
                    if !near {
                        problems.push(Problem::Warning(format!(
                            "Found invalid structure reference [ {name} @ [{}, {}] ] for chunk [{}, {}].",
                            source[0], source[1], chunk[0], chunk[1]
                        )));
                    }
                    near
                })
                .collect();
            if !kept.is_empty() {
                references.set(structure, &kept);
            }
        }
    }
    (starts, references)
}
