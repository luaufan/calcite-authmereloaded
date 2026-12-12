use std::sync::{Arc, OnceLock};

use calcite_nbt::Tag;

use crate::respawn::BedBehavior;
use crate::spawns::{SpawnCost, Spawner};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriState {
    True,
    False,
    Default,
}

impl TriState {
    pub fn to_bool(self, default: bool) -> bool {
        match self {
            TriState::True => true,
            TriState::False => false,
            TriState::Default => default,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnSettings {
    pub categories: Vec<(usize, Vec<Spawner>)>,
    pub costs: Vec<SpawnCost>,
}

impl SpawnSettings {
    pub fn category(&self, category: usize) -> Option<&[Spawner]> {
        self.categories.iter().find(|(index, _)| *index == category).map(|(_, spawners)| spawners.as_slice())
    }

    pub fn spawners(&self, category: usize) -> &[Spawner] {
        self.category(category).unwrap_or(&[])
    }

    pub fn cost(&self, entity_type: u16) -> Option<&SpawnCost> {
        self.costs.iter().find(|cost| cost.entity_type == entity_type)
    }

    pub fn is_empty(&self) -> bool {
        self.categories.is_empty() && self.costs.is_empty()
    }
}

#[derive(Clone, Debug)]
pub enum EnvValue {
    Bool(bool),
    Float(f32),
    Int(i32),
    Rgb([f32; 3]),
    Argb([f32; 4]),
    TriState(TriState),
    MoonPhase(u8),
    Activity(&'static str),
    BedRule(BedBehavior),
    Spawns(Arc<SpawnSettings>),
    Particles(Arc<[(Tag, f32)]>),
    Opaque(Arc<Tag>),
    FloatAlpha(f32, f32),
    GrayBlend(f32, f32),
}

fn same_floats(left: &[f32], right: &[f32]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| java_float_bits(*a) == java_float_bits(*b))
}

fn java_float_bits(value: f32) -> u32 {
    if value.is_nan() { f32::NAN.to_bits() } else { value.to_bits() }
}

pub(crate) fn same_tags(left: &Tag, right: &Tag) -> bool {
    left.to_string() == right.to_string()
}

impl EnvValue {
    pub fn boolean(&self) -> bool {
        match self {
            EnvValue::Bool(value) => *value,
            other => panic!("{other:?} is not a boolean attribute value"),
        }
    }

    pub fn float(&self) -> f32 {
        match self {
            EnvValue::Float(value) => *value,
            other => panic!("{other:?} is not a float attribute value"),
        }
    }

    pub fn tri_state(&self) -> TriState {
        match self {
            EnvValue::TriState(value) => *value,
            other => panic!("{other:?} is not a tri-state attribute value"),
        }
    }

    pub fn moon_phase(&self) -> u8 {
        match self {
            EnvValue::MoonPhase(value) => *value,
            other => panic!("{other:?} is not a moon phase"),
        }
    }

    pub fn activity(&self) -> &'static str {
        match self {
            EnvValue::Activity(value) => value,
            other => panic!("{other:?} is not an activity"),
        }
    }

    pub fn bed_rule(&self) -> BedBehavior {
        match self {
            EnvValue::BedRule(value) => *value,
            other => panic!("{other:?} is not a bed rule"),
        }
    }

    pub fn spawns(&self) -> &Arc<SpawnSettings> {
        match self {
            EnvValue::Spawns(value) => value,
            other => panic!("{other:?} is not a mob spawn setting"),
        }
    }

    pub fn argb(&self) -> [f32; 4] {
        match self {
            EnvValue::Argb(value) => *value,
            other => panic!("{other:?} is not an ARGB color"),
        }
    }

    pub fn same(&self, other: &EnvValue) -> bool {
        match (self, other) {
            (EnvValue::Bool(a), EnvValue::Bool(b)) => a == b,
            (EnvValue::Float(a), EnvValue::Float(b)) => same_floats(&[*a], &[*b]),
            (EnvValue::Int(a), EnvValue::Int(b)) => a == b,
            (EnvValue::Rgb(a), EnvValue::Rgb(b)) => same_floats(a, b),
            (EnvValue::Argb(a), EnvValue::Argb(b)) => same_floats(a, b),
            (EnvValue::TriState(a), EnvValue::TriState(b)) => a == b,
            (EnvValue::MoonPhase(a), EnvValue::MoonPhase(b)) => a == b,
            (EnvValue::Activity(a), EnvValue::Activity(b)) => a == b,
            (EnvValue::BedRule(a), EnvValue::BedRule(b)) => a.same(b),
            (EnvValue::Spawns(a), EnvValue::Spawns(b)) => a == b,
            (EnvValue::Particles(a), EnvValue::Particles(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| same_tags(&x.0, &y.0) && same_floats(&[x.1], &[y.1]))
            }
            (EnvValue::Opaque(a), EnvValue::Opaque(b)) => same_tags(a, b),
            (EnvValue::FloatAlpha(a, b), EnvValue::FloatAlpha(c, d)) | (EnvValue::GrayBlend(a, b), EnvValue::GrayBlend(c, d)) => same_floats(&[*a, *b], &[*c, *d]),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Override,
    AlphaBlend,
    Add,
    Subtract,
    Multiply,
    BlendToGray,
    Minimum,
    Maximum,
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Xnor,
    Append,
    Overlay,
}

const OPERATIONS: [(&str, Operation); 16] = [
    ("override", Operation::Override),
    ("alpha_blend", Operation::AlphaBlend),
    ("add", Operation::Add),
    ("subtract", Operation::Subtract),
    ("multiply", Operation::Multiply),
    ("blend_to_gray", Operation::BlendToGray),
    ("minimum", Operation::Minimum),
    ("maximum", Operation::Maximum),
    ("and", Operation::And),
    ("nand", Operation::Nand),
    ("or", Operation::Or),
    ("nor", Operation::Nor),
    ("xor", Operation::Xor),
    ("xnor", Operation::Xnor),
    ("append", Operation::Append),
    ("overlay", Operation::Overlay),
];

impl Operation {
    pub fn named(name: &str) -> Option<Operation> {
        OPERATIONS.iter().find(|(known, _)| *known == name).map(|(_, operation)| *operation)
    }
}

#[derive(Clone, Debug)]
pub struct AttributeEntry {
    pub attribute: usize,
    pub operation: Operation,
    pub argument: EnvValue,
}

#[derive(Clone, Copy, Debug)]
pub enum Easing {
    Named(&'static str),
    Bezier([f32; 4]),
}

#[derive(Clone, Debug)]
pub struct AttributeTrack {
    pub attribute: usize,
    pub operation: Operation,
    pub keyframes: Vec<(i32, EnvValue)>,
    pub easing: Easing,
}

static DEFAULTS: OnceLock<Vec<EnvValue>> = OnceLock::new();

pub fn install_attribute_defaults(defaults: Vec<EnvValue>) {
    if DEFAULTS.set(defaults).is_err() {
        panic!("the environment attribute defaults are installed once per process");
    }
}

pub fn attribute_default(attribute: usize) -> &'static EnvValue {
    &DEFAULTS.get().expect("the world registries are loaded before attribute defaults are read")[attribute]
}

static BIOME_ATTRIBUTES: OnceLock<Vec<Vec<AttributeEntry>>> = OnceLock::new();

pub fn install_biome_attributes(biomes: Vec<Vec<AttributeEntry>>) {
    if BIOME_ATTRIBUTES.set(biomes).is_err() {
        panic!("the biome attributes are installed once per process");
    }
}

pub fn biome_attributes(biome: u32) -> &'static [AttributeEntry] {
    BIOME_ATTRIBUTES
        .get()
        .expect("the world registries are loaded before biome attributes are read")
        .get(biome as usize)
        .map_or(&[], Vec::as_slice)
}

pub fn every_biome_attribute() -> impl Iterator<Item = &'static AttributeEntry> {
    BIOME_ATTRIBUTES.get().expect("the world registries are loaded before biome attributes are read").iter().flatten()
}

pub fn attributes_provided_by_biomes() -> &'static [usize] {
    static PROVIDED: OnceLock<Vec<usize>> = OnceLock::new();
    PROVIDED.get_or_init(|| {
        let biomes = BIOME_ATTRIBUTES.get().expect("the world registries are loaded before biome attributes are read");
        let mut provided: Vec<usize> = Vec::new();
        for entry in biomes.iter().flatten() {
            if !provided.contains(&entry.attribute) {
                provided.push(entry.attribute);
            }
        }
        provided
    })
}
