mod aliases;
mod corners;
pub mod elements;
mod free;
mod placement;

pub use aliases::Aliases;
pub use placement::{JigsawStart, Unplaced, add_pieces};

use crate::definition::{ElementDef, Projection};
use calcite_worldgen::template::template_name;
use crate::geometry::Rotation;

pub struct Junction {
    pub source_x: i32,
    pub source_ground_y: i32,
    pub source_z: i32,
    pub delta_y: i32,
    pub dest_projection: Projection,
}

pub struct JigsawPiece {
    pub element: &'static ElementDef,
    pub position: [i32; 3],
    pub rotation: Rotation,
    pub ground_level_delta: i32,
    pub junctions: Vec<Junction>,
    pub apply_waterlogging: bool,
}

impl JigsawPiece {
    pub fn description(&self) -> String {
        describe(self.element)
    }
}

pub fn describe(element: &ElementDef) -> String {
    match element {
        ElementDef::Empty => "empty".to_owned(),
        ElementDef::Single { template, legacy, .. } => {
            let kind = if *legacy { "legacy_single" } else { "single" };
            format!("{kind}:{}", template_name(*template))
        }
        ElementDef::Feature { feature_tag: calcite_nbt::Tag::String(name), .. } => format!("feature:{name}"),
        ElementDef::Feature { feature_tag, .. } => format!("feature:{feature_tag}"),
        ElementDef::List { elements, .. } => {
            let inner: Vec<String> = elements.iter().map(describe).collect();
            format!("list[{}]", inner.join(","))
        }
    }
}

pub fn projection(element: &ElementDef) -> Projection {
    match element {
        ElementDef::Empty => Projection::TerrainMatching,
        ElementDef::Single { projection, .. } | ElementDef::Feature { projection, .. } | ElementDef::List { projection, .. } => *projection,
    }
}
