use std::sync::OnceLock;

use crate::SoundEvent;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnCondition {
    Always,
    Biomes(&'static [&'static str]),
    Structures(&'static [&'static str]),
    MoonBrightness(Option<f64>, Option<f64>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnSelector {
    pub priority: i32,
    pub condition: SpawnCondition,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantSpawn {
    pub registry: &'static str,
    pub key: &'static str,
    pub selectors: &'static [SpawnSelector],
}

pub struct Variants {
    pub spawns: Vec<VariantSpawn>,
    pub sounds: Vec<SoundVariant>,
    pub paintings: Vec<PaintingSize>,
}

static VARIANTS: OnceLock<Variants> = OnceLock::new();

pub fn install_variants(variants: Variants) {
    if VARIANTS.set(variants).is_err() {
        panic!("the variants are installed once per process");
    }
}

fn variants() -> &'static Variants {
    VARIANTS.get().expect("the world registries are loaded before variants are read")
}

pub fn variant_spawns(registry: &str) -> impl Iterator<Item = &'static VariantSpawn> {
    variants().spawns.iter().filter(move |variant| variant.registry == registry)
}

pub fn all_variant_spawns() -> impl Iterator<Item = &'static VariantSpawn> {
    variants().spawns.iter()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundVariant {
    pub registry: &'static str,
    pub key: &'static str,
    pub adult: &'static [(&'static str, SoundEvent)],
    pub baby: Option<&'static [(&'static str, SoundEvent)]>,
}

pub fn variant_sound(registry: &str, key: &str, baby: bool, sound: &str) -> Option<SoundEvent> {
    let variant = variants().sounds.iter().find(|variant| variant.registry == registry && variant.key == key)?;
    let set = variant.baby.filter(|_| baby).unwrap_or(variant.adult);
    set.iter().find(|(name, _)| *name == sound).map(|(_, event)| *event)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaintingSize {
    pub key: &'static str,
    pub width: i32,
    pub height: i32,
}

pub fn painting_size(key: &str) -> Option<&'static PaintingSize> {
    variants().paintings.iter().find(|size| size.key == key)
}
